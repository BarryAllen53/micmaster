use super::filters::{Biquad, Lr4};
use super::{db_to_lin, lin_to_db, time_coef};
use crate::config::PopFilterCfg;

#[derive(Clone, Copy)]
struct Split {
    low: Lr4,
    high: Lr4,
    mid_hp: Biquad,
    mid_lp: Biquad,
}

pub struct PopFilter {
    enabled: bool,
    splits: Vec<Split>,
    lows: Vec<f32>,
    highs: Vec<f32>,
    sensitivity: f32,
    max_reduction: f32,
    env_attack: f32,
    env_release: f32,
    gain_attack: f32,
    gain_release: f32,
    low_env: f32,
    mid_env: f32,
    reduction_db: f32,
    pub gain_reduction_db: f32,
}

impl PopFilter {
    pub fn new(fs: f32, c: &PopFilterCfg, channels: usize) -> Self {
        let f = c.frequency.clamp(60.0, 400.0);
        let split =
            Split { low: Lr4::lowpass(fs, f), high: Lr4::highpass(fs, f), mid_hp: Biquad::highpass(fs, 400.0, 0.707), mid_lp: Biquad::lowpass(fs, 3000.0, 0.707) };
        Self {
            enabled: c.enabled,
            splits: vec![split; channels],
            lows: vec![0.0; channels],
            highs: vec![0.0; channels],
            sensitivity: c.sensitivity_db,
            max_reduction: c.max_reduction_db.abs(),
            env_attack: time_coef(fs, 0.5),
            env_release: time_coef(fs, 25.0),
            gain_attack: time_coef(fs, 0.3),
            gain_release: time_coef(fs, 60.0),
            low_env: 0.0,
            mid_env: 0.0,
            reduction_db: 0.0,
            gain_reduction_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &PopFilter) {
        for (s, o) in self.splits.iter_mut().zip(old.splits.iter()) {
            s.low.adopt(&o.low);
            s.high.adopt(&o.high);
            s.mid_hp = o.mid_hp.retuned(&s.mid_hp);
            s.mid_lp = o.mid_lp.retuned(&s.mid_lp);
        }
        self.low_env = old.low_env;
        self.mid_env = old.mid_env;
        self.reduction_db = old.reduction_db;
    }

    #[inline]
    fn follow(env: &mut f32, v: f32, attack: f32, release: f32) {
        let c = if v > *env { attack } else { release };
        *env = c * *env + (1.0 - c) * v;
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            self.gain_reduction_db = 0.0;
            return;
        }
        let mut low_peak = 0f32;
        let mut mid_peak = 0f32;
        for (i, (v, s)) in x.iter().zip(self.splits.iter_mut()).enumerate() {
            let low = s.low.process(*v);
            self.lows[i] = low;
            self.highs[i] = s.high.process(*v);
            low_peak = low_peak.max(low.abs());
            mid_peak = mid_peak.max(s.mid_lp.process(s.mid_hp.process(*v)).abs());
        }
        Self::follow(&mut self.low_env, low_peak, self.env_attack, self.env_release);
        Self::follow(&mut self.mid_env, mid_peak, self.env_attack, self.env_release);
        let low_db = lin_to_db(self.low_env);
        let excess = low_db - lin_to_db(self.mid_env) - self.sensitivity;
        let target = if low_db > -45.0 && excess > 0.0 { excess.min(self.max_reduction) } else { 0.0 };
        let c = if target > self.reduction_db { self.gain_attack } else { self.gain_release };
        self.reduction_db = c * self.reduction_db + (1.0 - c) * target;
        self.gain_reduction_db = self.reduction_db;
        let g = db_to_lin(-self.reduction_db);
        for (i, v) in x.iter_mut().enumerate() {
            *v = self.highs[i] + self.lows[i] * g;
        }
    }
}
