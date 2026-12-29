use super::filters::Biquad;
use super::{db_to_lin, time_coef};
use crate::config::AutoMasterCfg;

const LEVEL_MS: f32 = 400.0;
const STEP_LIMIT_DB: f32 = 3.0;
const SLEW: f32 = 0.012;
const QUIET_POWER: f32 = 1e-8;
const LOW_SHELF_HZ: f32 = 110.0;
const HIGH_SHELF_HZ: f32 = 9000.0;
const K_SHELF_HZ: f32 = 1681.97;
const K_SHELF_DB: f32 = 4.0;
const K_SHELF_Q: f32 = 0.7072;
const K_HIGH_PASS_HZ: f32 = 38.14;
const K_HIGH_PASS_Q: f32 = 0.5003;

pub struct AutoMaster {
    enabled: bool,
    fs: f32,
    target_db: f32,
    max_db: f32,
    follow: f32,
    level_coef: f32,
    rate: f32,
    power: f32,
    filters: Vec<[Biquad; 2]>,
    weighting: Vec<[Biquad; 2]>,
    tone: [f32; 2],
    pub gain_db: f32,
}

impl AutoMaster {
    pub fn new(fs: f32, c: &AutoMasterCfg, channels: usize) -> Self {
        let speed = c.speed_ms.clamp(200.0, 20000.0);
        Self {
            enabled: c.enabled,
            fs,
            target_db: c.target_db.clamp(-40.0, -6.0),
            max_db: c.max_gain_db.clamp(0.0, 18.0),
            follow: c.tone_follow.clamp(0.0, 1.0),
            level_coef: time_coef(fs, LEVEL_MS),
            rate: 1.0 - time_coef(fs, speed),
            power: 0.0,
            filters: vec![[Biquad::low_shelf(fs, LOW_SHELF_HZ, 0.7, 0.0), Biquad::high_shelf(fs, HIGH_SHELF_HZ, 0.7, 0.0)]; channels],
            weighting: vec![[Biquad::high_shelf(fs, K_SHELF_HZ, K_SHELF_Q, K_SHELF_DB), Biquad::highpass(fs, K_HIGH_PASS_HZ, K_HIGH_PASS_Q)]; channels],
            tone: [0.0; 2],
            gain_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &AutoMaster) {
        self.power = old.power;
        self.gain_db = old.gain_db;
        self.tone = old.tone;
        for (f, o) in self.filters.iter_mut().zip(old.filters.iter()) {
            *f = *o;
        }
        for (w, o) in self.weighting.iter_mut().zip(old.weighting.iter()) {
            *w = *o;
        }
        self.reshape();
    }

    pub fn update(&mut self, register: f32) {
        if !self.enabled {
            return;
        }
        let low = (-register).max(0.0);
        let high = register.max(0.0);
        let want = [self.follow * (0.8 * high - 1.0 * low), self.follow * (1.0 * low - 1.0 * high)];
        for (t, w) in self.tone.iter_mut().zip(want.iter()) {
            *t += (w - *t) * SLEW;
        }
        self.reshape();
    }

    fn reshape(&mut self) {
        let next = [Biquad::low_shelf(self.fs, LOW_SHELF_HZ, 0.7, self.tone[0]), Biquad::high_shelf(self.fs, HIGH_SHELF_HZ, 0.7, self.tone[1])];
        for set in &mut self.filters {
            for (f, n) in set.iter_mut().zip(next.iter()) {
                *f = f.retuned(n);
            }
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], speaking: bool) {
        if !self.enabled {
            return;
        }
        let weighted = x.iter().zip(self.weighting.iter_mut()).map(|(v, [shelf, hp])| hp.process(shelf.process(*v)).powi(2)).sum::<f32>() / x.len().max(1) as f32;
        if speaking {
            self.power = self.level_coef * self.power + (1.0 - self.level_coef) * weighted;
            if self.power > QUIET_POWER {
                let level_db = 10.0 * self.power.log10();
                let want = (self.target_db - level_db).clamp(-self.max_db, self.max_db);
                self.gain_db += (want - self.gain_db).clamp(-STEP_LIMIT_DB, STEP_LIMIT_DB) * self.rate;
            }
        }
        let g = db_to_lin(self.gain_db);
        for (v, set) in x.iter_mut().zip(self.filters.iter_mut()) {
            *v = set.iter_mut().fold(*v * g, |acc, f| f.process(acc));
        }
    }
}
