use super::filters::Biquad;
use super::{db_to_lin, pow_to_db, time_coef};
use crate::config::{DynBand, DynamicEqCfg};

struct Band {
    filter: Biquad,
    threshold: f32,
    slope: f32,
    max_reduction: f32,
    band_env: f32,
    full_env: f32,
    reduction_db: f32,
}

pub struct DynamicEq {
    enabled: bool,
    bands: Vec<Band>,
    env_attack: f32,
    env_release: f32,
    gain_attack: f32,
    gain_release: f32,
    pub max_reduction_db: f32,
}

impl Band {
    fn new(fs: f32, b: &DynBand) -> Self {
        Self {
            filter: Biquad::bandpass(fs, b.frequency, b.q),
            threshold: b.threshold_db,
            slope: 1.0 - 1.0 / b.ratio.max(1.0),
            max_reduction: b.max_reduction_db.abs(),
            band_env: 0.0,
            full_env: 0.0,
            reduction_db: 0.0,
        }
    }
}

impl DynamicEq {
    pub fn new(fs: f32, c: &DynamicEqCfg) -> Self {
        Self {
            enabled: c.enabled,
            bands: c.bands.iter().filter(|b| b.enabled).map(|b| Band::new(fs, b)).collect(),
            env_attack: time_coef(fs, 5.0),
            env_release: time_coef(fs, 80.0),
            gain_attack: time_coef(fs, 8.0),
            gain_release: time_coef(fs, 120.0),
            max_reduction_db: 0.0,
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
            self.max_reduction_db = 0.0;
            return x;
        }
        let mut y = x;
        let mut most = 0f32;
        for b in &mut self.bands {
            let band = b.filter.process(y);
            Self::follow(&mut b.band_env, band * band, self.env_attack, self.env_release);
            Self::follow(&mut b.full_env, y * y, self.env_attack, self.env_release);
            let full_db = pow_to_db(b.full_env);
            let relative = pow_to_db(b.band_env) - full_db;
            let audible = full_db > -55.0;
            let over = relative - b.threshold;
            let target = if audible && over > 0.0 { (over * b.slope).min(b.max_reduction) } else { 0.0 };
            let c = if target > b.reduction_db { self.gain_attack } else { self.gain_release };
            b.reduction_db = c * b.reduction_db + (1.0 - c) * target;
            most = most.max(b.reduction_db);
            y += (db_to_lin(-b.reduction_db) - 1.0) * band;
        }
        self.max_reduction_db = most;
        y
    }
}
