use super::filters::{adopt_all, Biquad};
use super::{db_to_lin, pow_to_db, power, time_coef};
use crate::config::{DynBand, DynamicEqCfg};

struct Band {
    filters: Vec<Biquad>,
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
    scratch: Vec<f32>,
    env_attack: f32,
    env_release: f32,
    gain_attack: f32,
    gain_release: f32,
    pub max_reduction_db: f32,
}

impl Band {
    fn new(fs: f32, b: &DynBand, channels: usize) -> Self {
        Self {
            filters: vec![Biquad::bandpass(fs, b.frequency, b.q); channels],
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
    pub fn new(fs: f32, c: &DynamicEqCfg, channels: usize) -> Self {
        Self {
            enabled: c.enabled,
            bands: c.bands.iter().filter(|b| b.enabled).map(|b| Band::new(fs, b, channels)).collect(),
            scratch: vec![0.0; channels],
            env_attack: time_coef(fs, 5.0),
            env_release: time_coef(fs, 80.0),
            gain_attack: time_coef(fs, 8.0),
            gain_release: time_coef(fs, 120.0),
            max_reduction_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &DynamicEq) {
        if self.bands.len() != old.bands.len() {
            return;
        }
        for (b, o) in self.bands.iter_mut().zip(old.bands.iter()) {
            adopt_all(&mut b.filters, &o.filters);
            b.band_env = o.band_env;
            b.full_env = o.full_env;
            b.reduction_db = o.reduction_db;
        }
    }

    #[inline]
    fn follow(env: &mut f32, v: f32, attack: f32, release: f32) {
        let c = if v > *env { attack } else { release };
        *env = c * *env + (1.0 - c) * v;
    }

    #[inline]
    pub fn process(&mut self, y: &mut [f32]) {
        if !self.enabled {
            self.max_reduction_db = 0.0;
            return;
        }
        let mut most = 0f32;
        for b in &mut self.bands {
            for ((s, f), v) in self.scratch.iter_mut().zip(b.filters.iter_mut()).zip(y.iter()) {
                *s = f.process(*v);
            }
            Self::follow(&mut b.band_env, power(&self.scratch), self.env_attack, self.env_release);
            Self::follow(&mut b.full_env, power(y), self.env_attack, self.env_release);
            let full_db = pow_to_db(b.full_env);
            let relative = pow_to_db(b.band_env) - full_db;
            let audible = full_db > -55.0;
            let over = relative - b.threshold;
            let target = if audible && over > 0.0 { (over * b.slope).min(b.max_reduction) } else { 0.0 };
            let c = if target > b.reduction_db { self.gain_attack } else { self.gain_release };
            b.reduction_db = c * b.reduction_db + (1.0 - c) * target;
            most = most.max(b.reduction_db);
            let g = db_to_lin(-b.reduction_db) - 1.0;
            for (v, s) in y.iter_mut().zip(self.scratch.iter()) {
                *v += g * s;
            }
        }
        self.max_reduction_db = most;
    }
}
