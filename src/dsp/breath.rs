use super::{db_to_lin, pow_to_db, power, scale, time_coef};
use crate::config::BreathCfg;

const AUDIBLE_DB: f32 = -70.0;

pub struct BreathReducer {
    enabled: bool,
    floor: f32,
    after_speech: u32,
    level_coef: f32,
    power: f32,
    fall: f32,
    rise: f32,
    gain: f32,
    pub active: bool,
}

impl BreathReducer {
    pub fn new(fs: f32, c: &BreathCfg) -> Self {
        let s = c.sensitivity.clamp(0.0, 1.0);
        Self {
            enabled: c.enabled,
            floor: db_to_lin(-c.reduction_db.abs()),
            after_speech: ((0.3 - 0.25 * s) * fs) as u32,
            level_coef: time_coef(fs, 20.0),
            power: 0.0,
            fall: time_coef(fs, 25.0),
            rise: time_coef(fs, 4.0),
            gain: 1.0,
            active: false,
        }
    }

    pub fn adopt(&mut self, old: &BreathReducer) {
        self.power = old.power;
        self.gain = old.gain;
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], silence_samples: u32) {
        if !self.enabled {
            self.active = false;
            return;
        }
        self.power = self.level_coef * self.power + (1.0 - self.level_coef) * power(x);
        let reducing = silence_samples > self.after_speech;
        self.active = reducing && pow_to_db(self.power) > AUDIBLE_DB;
        let target = if reducing { self.floor } else { 1.0 };
        let coef = if target < self.gain { self.fall } else { self.rise };
        self.gain = coef * self.gain + (1.0 - coef) * target;
        scale(x, self.gain);
    }
}
