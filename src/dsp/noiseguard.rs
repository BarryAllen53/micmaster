use super::filters::Lr4;
use super::{db_to_lin, pow_to_db, power, time_coef};
use crate::config::NoiseGuardCfg;

const SPLIT_HZ: f32 = 250.0;
const FLOOR_RISE_DB_PER_S: f32 = 2.0;
const SPEECH_CAP_SHARE: f32 = 0.4;
const START_FLOOR: f32 = 1.0;
const MIN_REDUCTION_DB: f32 = 0.01;

#[derive(Clone, Copy)]
struct Band {
    power: f32,
    floor: f32,
    reduction_db: f32,
}

pub struct NoiseGuard {
    enabled: bool,
    split_low: Vec<Lr4>,
    split_high: Vec<Lr4>,
    lows: Vec<f32>,
    highs: Vec<f32>,
    bands: [Band; 2],
    power_coef: f32,
    floor_fall: f32,
    floor_rise: f32,
    margin: f32,
    max_reduction_db: f32,
    attack: f32,
    release: f32,
    pub reduction_db: f32,
}

impl NoiseGuard {
    pub fn new(fs: f32, c: &NoiseGuardCfg, channels: usize) -> Self {
        let band = Band { power: 0.0, floor: START_FLOOR, reduction_db: 0.0 };
        Self {
            enabled: c.enabled,
            split_low: vec![Lr4::lowpass(fs, SPLIT_HZ); channels],
            split_high: vec![Lr4::highpass(fs, SPLIT_HZ); channels],
            lows: vec![0.0; channels],
            highs: vec![0.0; channels],
            bands: [band; 2],
            power_coef: time_coef(fs, 20.0),
            floor_fall: time_coef(fs, 60.0),
            floor_rise: 10f32.powf(FLOOR_RISE_DB_PER_S / 10.0 / fs),
            margin: db_to_lin(2.0 * c.margin_db.max(0.0)),
            max_reduction_db: c.max_reduction_db.abs(),
            attack: time_coef(fs, 40.0),
            release: time_coef(fs, 3.0),
            reduction_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &NoiseGuard) {
        self.bands = old.bands;
    }

    #[inline]
    fn band_gain(&self, band: &mut Band, p: f32, track: bool, cap: f32) -> f32 {
        let k = self.power_coef;
        band.power = k * band.power + (1.0 - k) * p;
        if track {
            if band.power < band.floor {
                band.floor = self.floor_fall * band.floor + (1.0 - self.floor_fall) * band.power;
            } else {
                band.floor *= self.floor_rise;
            }
        }
        let limit = band.floor * self.margin;
        let target = if band.power < limit { pow_to_db(limit / band.power.max(1e-20)).min(cap) } else { 0.0 };
        let c = if target > band.reduction_db { self.attack } else { self.release };
        band.reduction_db = c * band.reduction_db + (1.0 - c) * target;
        if band.reduction_db < MIN_REDUCTION_DB {
            1.0
        } else {
            db_to_lin(-band.reduction_db)
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], open: bool, speech: bool) {
        if !self.enabled {
            self.reduction_db = 0.0;
            return;
        }
        for (i, v) in x.iter().enumerate() {
            self.lows[i] = self.split_low[i].process(*v);
            self.highs[i] = self.split_high[i].process(*v);
        }
        let cap = if speech { self.max_reduction_db * SPEECH_CAP_SHARE } else { self.max_reduction_db };
        let mut bands = self.bands;
        let g_low = self.band_gain(&mut bands[0], power(&self.lows), open, cap);
        let g_high = self.band_gain(&mut bands[1], power(&self.highs), open, cap);
        self.bands = bands;
        self.reduction_db = bands[0].reduction_db.max(bands[1].reduction_db);
        for (i, v) in x.iter_mut().enumerate() {
            *v = self.lows[i] * g_low + self.highs[i] * g_high;
        }
    }
}
