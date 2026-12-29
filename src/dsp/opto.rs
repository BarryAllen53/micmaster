use super::{db_to_lin, pow_to_db, power, scale, time_coef};
use crate::config::OptoCfg;

const KNEE_DB: f32 = 8.0;

pub struct OptoCompressor {
    enabled: bool,
    threshold: f32,
    ratio: f32,
    mix: f32,
    makeup: f32,
    rms_coef: f32,
    attack: f32,
    fast_release: f32,
    slow_attack: f32,
    slow_release: f32,
    power: f32,
    fast: f32,
    slow: f32,
    pub gain_reduction_db: f32,
}

impl OptoCompressor {
    pub fn new(fs: f32, c: &OptoCfg) -> Self {
        let release = c.release_ms.max(5.0);
        Self {
            enabled: c.enabled,
            threshold: c.threshold_db,
            ratio: c.ratio.max(1.0),
            mix: c.mix.clamp(0.0, 1.0),
            makeup: db_to_lin(c.makeup_db),
            rms_coef: time_coef(fs, 8.0),
            attack: time_coef(fs, c.attack_ms.max(0.1)),
            fast_release: time_coef(fs, release),
            slow_attack: time_coef(fs, 400.0),
            slow_release: time_coef(fs, release * 12.0),
            power: 0.0,
            fast: 0.0,
            slow: 0.0,
            gain_reduction_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &OptoCompressor) {
        self.power = old.power;
        self.fast = old.fast;
        self.slow = old.slow;
    }

    #[inline]
    fn curve(&self, level_db: f32) -> f32 {
        let over = level_db - self.threshold;
        let slope = 1.0 - 1.0 / self.ratio;
        if 2.0 * over < -KNEE_DB {
            0.0
        } else if 2.0 * over.abs() <= KNEE_DB {
            slope * (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB)
        } else {
            slope * over
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            self.gain_reduction_db = 0.0;
            return;
        }
        self.power = self.rms_coef * self.power + (1.0 - self.rms_coef) * power(x);
        let target = self.curve(pow_to_db(self.power));
        let c = if target > self.fast { self.attack } else { self.fast_release };
        self.fast = c * self.fast + (1.0 - c) * target;
        let s = if target > self.slow { self.slow_attack } else { self.slow_release };
        self.slow = s * self.slow + (1.0 - s) * target;
        let reduction = self.fast.max(self.slow);
        self.gain_reduction_db = reduction;
        scale(x, (1.0 + (db_to_lin(-reduction) - 1.0) * self.mix) * self.makeup);
    }
}
