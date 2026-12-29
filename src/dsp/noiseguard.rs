use super::crossover::Crossover;
use super::{db_to_lin, pow_to_db, power, time_coef};
use crate::config::NoiseGuardCfg;

const CROSSOVERS: [f32; 4] = [250.0, 1000.0, 3500.0, 7500.0];
const BANDS: usize = CROSSOVERS.len() + 1;
const SPEECH_CAP: [f32; BANDS] = [0.4, 0.4, 0.7, 1.0, 1.0];
const SUBWINDOWS: usize = 10;
const SUBWINDOW_SECONDS: f32 = 0.3;
const FIRST_LOOK_SECONDS: f32 = 0.25;
const MINIMUM_BIAS: f32 = 1.35;
const SLOPE: f32 = 1.5;
const MIN_REDUCTION_DB: f32 = 0.01;
const SILENCE: f32 = 1e-12;
const AIR_SNR_NEEDED_DB: f32 = 14.0;

#[derive(Clone, Copy)]
struct Band {
    power: f32,
    slow: f32,
    lowest: [f32; SUBWINDOWS],
    current: f32,
    held: f32,
    voice: f32,
    reduction_db: f32,
}

impl Band {
    fn new() -> Self {
        Self { power: 0.0, slow: 0.0, lowest: [f32::MAX; SUBWINDOWS], current: f32::MAX, held: f32::MAX, voice: 0.0, reduction_db: 0.0 }
    }

    fn floor(&self) -> f32 {
        let lowest = self.held.min(self.current);
        if lowest == f32::MAX {
            0.0
        } else {
            lowest * MINIMUM_BIAS
        }
    }
}

#[derive(Clone, Copy)]
struct Timing {
    power: f32,
    slow: f32,
    voice: f32,
    attack: f32,
    release: f32,
}

pub struct NoiseGuard {
    enabled: bool,
    split: Crossover,
    bands: [Band; BANDS],
    timing: Timing,
    margin_db: f32,
    max_reduction_db: f32,
    subwindow: u32,
    first_look: u32,
    age: u32,
    count: u32,
    slot: usize,
    pub reduction_db: f32,
}

impl NoiseGuard {
    pub fn new(fs: f32, c: &NoiseGuardCfg, channels: usize) -> Self {
        Self {
            enabled: c.enabled,
            split: Crossover::new(fs, &CROSSOVERS, channels),
            bands: [Band::new(); BANDS],
            timing: Timing {
                power: time_coef(fs, 15.0),
                slow: time_coef(fs, 60.0),
                voice: time_coef(fs, 2000.0),
                attack: time_coef(fs, 45.0),
                release: time_coef(fs, 3.0),
            },
            margin_db: c.margin_db.max(0.0),
            max_reduction_db: c.max_reduction_db.abs(),
            subwindow: (SUBWINDOW_SECONDS * fs) as u32,
            first_look: (FIRST_LOOK_SECONDS * fs) as u32,
            age: 0,
            count: 0,
            slot: 0,
            reduction_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &NoiseGuard) {
        self.split.adopt(&old.split);
        self.bands = old.bands;
        self.age = old.age;
        self.count = old.count;
        self.slot = old.slot;
    }

    pub fn noise_db(&self) -> f32 {
        pow_to_db(self.bands.iter().map(Band::floor).sum())
    }

    pub fn boost_room_db(&self, band: usize) -> f32 {
        let b = &self.bands[band.min(BANDS - 1)];
        let floor = b.floor();
        if !self.enabled || floor <= SILENCE || b.voice <= SILENCE {
            return f32::MAX;
        }
        (pow_to_db(b.voice) - pow_to_db(floor) - AIR_SNR_NEEDED_DB).max(0.0) * 0.5
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], speech: bool, own_voice: bool) {
        if !self.enabled {
            self.reduction_db = 0.0;
            return;
        }
        let ready = self.age >= self.first_look;
        self.age = self.age.saturating_add(1);
        let t = self.timing;
        let (margin, most) = (self.margin_db, self.max_reduction_db);
        let bands = &mut self.bands;
        let mut worst = 0f32;
        self.split.process(x, |i, samples| {
            let b = &mut bands[i];
            let p = power(samples);
            b.power = t.power * b.power + (1.0 - t.power) * p;
            b.slow = t.slow * b.slow + (1.0 - t.slow) * p;
            if own_voice {
                b.voice = t.voice * b.voice + (1.0 - t.voice) * p;
            }
            if !ready {
                return 1.0;
            }
            if b.slow > SILENCE {
                b.current = b.current.min(b.slow);
            }
            let floor = b.floor();
            let above = pow_to_db(b.power) - pow_to_db(floor);
            let cap = if speech { most * SPEECH_CAP[i] } else { most };
            let target = if floor > SILENCE && above < margin { ((margin - above) * SLOPE).min(cap) } else { 0.0 };
            let c = if target > b.reduction_db { t.attack } else { t.release };
            b.reduction_db = c * b.reduction_db + (1.0 - c) * target;
            worst = worst.max(b.reduction_db);
            if b.reduction_db < MIN_REDUCTION_DB {
                1.0
            } else {
                db_to_lin(-b.reduction_db)
            }
        });
        self.reduction_db = worst;
        if ready {
            self.count += 1;
            if self.count >= self.subwindow {
                self.count = 0;
                self.close_subwindow();
            }
        }
    }

    fn close_subwindow(&mut self) {
        for b in &mut self.bands {
            b.lowest[self.slot] = b.current;
            b.held = b.lowest.iter().fold(f32::MAX, |a, v| a.min(*v));
            b.current = f32::MAX;
        }
        self.slot = (self.slot + 1) % SUBWINDOWS;
    }
}
