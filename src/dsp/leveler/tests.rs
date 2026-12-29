use super::*;

const FS: f32 = 48_000.0;

struct Voice {
    leveler: Leveler,
    at: usize,
}

impl Voice {
    fn talk(&mut self, seconds: f32, db: f32, own: bool, noise_db: f32) -> f32 {
        let amp = db_to_lin(db) * std::f32::consts::SQRT_2;
        let mut sum = 0f32;
        let n = (seconds * FS) as usize;
        for _ in 0..n {
            let mut x = [amp * (std::f32::consts::TAU * 150.0 * (self.at as f32 / FS).fract()).sin()];
            self.at += 1;
            self.leveler.process(&mut x, own, noise_db);
            sum += x[0] * x[0];
        }
        10.0 * (sum / n as f32).log10()
    }
}

fn voice() -> Voice {
    Voice { leveler: Leveler::new(FS, &LevelerCfg::default()), at: 0 }
}

#[test]
fn a_loud_phrase_does_not_leave_the_normal_voice_quiet() {
    let mut v = voice();
    v.talk(8.0, -28.0, true, -80.0);
    let before = v.talk(2.0, -28.0, true, -80.0);
    let loud = v.talk(3.0, -14.0, true, -80.0);
    v.talk(0.4, -28.0, true, -80.0);
    let after = v.talk(1.0, -28.0, true, -80.0);
    assert!((before + 20.0).abs() < 1.0, "before {before}");
    assert!(loud < -10.0, "loud {loud}");
    assert!(before - after < 3.5, "before {before}, after {after}");
}

#[test]
fn other_voices_never_raise_the_gain() {
    let mut v = voice();
    v.talk(6.0, -25.0, true, -80.0);
    let gain = v.leveler.gain_db();
    v.talk(6.0, -45.0, false, -80.0);
    assert!((v.leveler.gain_db() - gain).abs() < 0.2);
}

#[test]
fn a_noisy_microphone_limits_the_boost() {
    let mut v = voice();
    v.talk(8.0, -45.0, true, -56.0);
    assert!(v.leveler.gain_db() <= SAFE_BOOST_DB + 0.1, "{}", v.leveler.gain_db());
}
