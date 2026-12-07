use super::filters::{Biquad, Lr4};
use super::{db_to_lin, lin_to_db, time_coef};
use crate::config::PopFilterCfg;

pub struct PopFilter {
    enabled: bool,
    split_low: Lr4,
    split_high: Lr4,
    mid_hp: Biquad,
    mid_lp: Biquad,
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
    pub fn new(fs: f32, c: &PopFilterCfg) -> Self {
        Self {
            enabled: c.enabled,
            split_low: Lr4::lowpass(fs, c.frequency.clamp(60.0, 400.0)),
            split_high: Lr4::highpass(fs, c.frequency.clamp(60.0, 400.0)),
            mid_hp: Biquad::highpass(fs, 400.0, 0.707),
            mid_lp: Biquad::lowpass(fs, 3000.0, 0.707),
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

    #[inline]
    fn follow(env: &mut f32, v: f32, attack: f32, release: f32) {
        let c = if v > *env { attack } else { release };
        *env = c * *env + (1.0 - c) * v;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if !self.enabled {
            self.gain_reduction_db = 0.0;
            return x;
        }
        let low = self.split_low.process(x);
        let high = self.split_high.process(x);
        let mid = self.mid_lp.process(self.mid_hp.process(x));
        Self::follow(&mut self.low_env, low.abs(), self.env_attack, self.env_release);
        Self::follow(&mut self.mid_env, mid.abs(), self.env_attack, self.env_release);
        let low_db = lin_to_db(self.low_env);
        let excess = low_db - lin_to_db(self.mid_env) - self.sensitivity;
        let target = if low_db > -45.0 && excess > 0.0 { excess.min(self.max_reduction) } else { 0.0 };
        let c = if target > self.reduction_db { self.gain_attack } else { self.gain_release };
        self.reduction_db = c * self.reduction_db + (1.0 - c) * target;
        self.gain_reduction_db = self.reduction_db;
        high + low * db_to_lin(-self.reduction_db)
    }
}
