use super::{db_to_lin, pow_to_db, power, scale, time_coef};
use crate::config::LevelerCfg;

const LEARN_SECONDS: f32 = 1.5;
const RISE_LIMIT_DB: f32 = 2.0;
const FALL_LIMIT_DB: f32 = 6.0;
const RIDE_HEADROOM_DB: f32 = 5.0;
const RIDE_SLOPE: f32 = 0.75;
const NOISE_LIMIT_DB: f32 = -50.0;
const SAFE_BOOST_DB: f32 = 6.0;

pub struct Leveler {
    enabled: bool,
    target: f32,
    max_boost: f32,
    max_cut: f32,
    level_coef: f32,
    learn_coef: f32,
    follow: f32,
    gain_coef: f32,
    ride_level_coef: f32,
    ride_attack: f32,
    ride_release: f32,
    learn_samples: u32,
    heard: u32,
    power: f32,
    ride_power: f32,
    voice_db: f32,
    base_db: f32,
    ride_db: f32,
}

impl Leveler {
    pub fn new(fs: f32, c: &LevelerCfg) -> Self {
        let speed = c.speed_ms.max(50.0);
        Self {
            enabled: c.enabled,
            target: c.target_db,
            max_boost: c.max_boost_db.max(0.0),
            max_cut: c.max_cut_db.max(0.0),
            level_coef: time_coef(fs, 300.0),
            learn_coef: 1.0 - time_coef(fs, 300.0),
            follow: 1.0 / (speed * 0.002 * fs),
            gain_coef: 1.0 - time_coef(fs, speed / 5.0),
            ride_level_coef: time_coef(fs, 60.0),
            ride_attack: time_coef(fs, 30.0),
            ride_release: time_coef(fs, 220.0),
            learn_samples: (LEARN_SECONDS * fs) as u32,
            heard: 0,
            power: 0.0,
            ride_power: 0.0,
            voice_db: c.target_db,
            base_db: 0.0,
            ride_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &Leveler) {
        self.heard = old.heard;
        self.power = old.power;
        self.ride_power = old.ride_power;
        self.voice_db = old.voice_db;
        self.base_db = old.base_db.clamp(-self.max_cut, self.max_boost);
        self.ride_db = old.ride_db;
    }

    pub fn gain_db(&self) -> f32 {
        if self.enabled {
            self.base_db - self.ride_db
        } else {
            0.0
        }
    }

    fn learn(&mut self, p: f32) {
        if self.heard == 0 {
            self.power = p;
        }
        self.power = self.level_coef * self.power + (1.0 - self.level_coef) * p;
        self.heard = self.heard.saturating_add(1);
        let away = pow_to_db(self.power) - self.voice_db;
        self.voice_db += if self.heard < self.learn_samples { away * self.learn_coef } else { away.clamp(-FALL_LIMIT_DB, RISE_LIMIT_DB) * self.follow };
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], own_voice: bool, noise_db: f32) {
        if !self.enabled {
            return;
        }
        let p = power(x);
        if own_voice {
            self.learn(p);
            let room = (NOISE_LIMIT_DB - noise_db).max(SAFE_BOOST_DB).min(self.max_boost);
            let want = (self.target - self.voice_db).clamp(-self.max_cut, room);
            self.base_db += (want - self.base_db) * self.gain_coef;
        }
        self.ride_power = self.ride_level_coef * self.ride_power + (1.0 - self.ride_level_coef) * p;
        let over = pow_to_db(self.ride_power) + self.base_db - self.target - RIDE_HEADROOM_DB;
        let want = (over * RIDE_SLOPE).clamp(0.0, self.max_cut);
        let c = if want > self.ride_db { self.ride_attack } else { self.ride_release };
        self.ride_db = c * self.ride_db + (1.0 - c) * want;
        scale(x, db_to_lin(self.base_db - self.ride_db));
    }
}

#[cfg(test)]
mod tests;
