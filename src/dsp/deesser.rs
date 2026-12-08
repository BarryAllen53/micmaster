use super::filters::Biquad;
use super::{db_to_lin, mean, time_coef};
use crate::config::DeEsserCfg;

const BAND_Q: f32 = 1.1;
const BAND_ENV_MS: f32 = 2.0;
const TOTAL_ENV_MS: f32 = 25.0;
const ATTACK_MS: f32 = 0.8;
const RELEASE_MS: f32 = 45.0;
const SLOPE: f32 = 1.0;
const QUIET_POWER: f32 = 1e-7;

pub struct DeEsser {
    enabled: bool,
    fs: f32,
    threshold_db: f32,
    max_db: f32,
    follow: bool,
    center: f32,
    detector: Biquad,
    bands: Vec<Biquad>,
    band_power: f32,
    total_power: f32,
    band_coef: f32,
    total_coef: f32,
    attack: f32,
    release: f32,
    reduction: f32,
    pub reduction_db: f32,
}

impl DeEsser {
    pub fn new(fs: f32, c: &DeEsserCfg, channels: usize) -> Self {
        let center = c.frequency.clamp(3000.0, fs * 0.42);
        Self {
            enabled: c.enabled,
            fs,
            threshold_db: c.threshold_db,
            max_db: c.max_reduction_db.clamp(0.0, 24.0),
            follow: c.follow_voice,
            center,
            detector: Biquad::bandpass(fs, center, BAND_Q),
            bands: vec![Biquad::bandpass(fs, center, BAND_Q); channels],
            band_power: 0.0,
            total_power: 0.0,
            band_coef: time_coef(fs, BAND_ENV_MS),
            total_coef: time_coef(fs, TOTAL_ENV_MS),
            attack: time_coef(fs, ATTACK_MS),
            release: time_coef(fs, RELEASE_MS),
            reduction: 0.0,
            reduction_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &DeEsser) {
        self.band_power = old.band_power;
        self.total_power = old.total_power;
        self.reduction = old.reduction;
        if !self.follow {
            return;
        }
        let next = Biquad::bandpass(self.fs, old.center, BAND_Q);
        self.center = old.center;
        self.detector = old.detector.retuned(&next);
        for (b, o) in self.bands.iter_mut().zip(old.bands.iter()) {
            *b = o.retuned(&next);
        }
    }

    pub fn follow(&self) -> bool {
        self.follow
    }

    pub fn retune(&mut self, hz: f32) {
        let hz = hz.clamp(3000.0, self.fs * 0.42);
        if (hz / self.center - 1.0).abs() < 0.002 {
            return;
        }
        self.center = hz;
        let next = Biquad::bandpass(self.fs, hz, BAND_Q);
        self.detector = self.detector.retuned(&next);
        for b in &mut self.bands {
            *b = b.retuned(&next);
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let m = mean(x);
        let band = self.detector.process(m);
        self.band_power = self.band_coef * self.band_power + (1.0 - self.band_coef) * band * band;
        self.total_power = self.total_coef * self.total_power + (1.0 - self.total_coef) * m * m;
        let target = if self.total_power > QUIET_POWER {
            let ratio_db = 10.0 * (self.band_power.max(1e-12) / self.total_power).log10();
            ((ratio_db - self.threshold_db) * SLOPE).clamp(0.0, self.max_db)
        } else {
            0.0
        };
        let coef = if target > self.reduction { self.attack } else { self.release };
        self.reduction = coef * self.reduction + (1.0 - coef) * target;
        self.reduction_db = self.reduction;
        let take = 1.0 - db_to_lin(-self.reduction);
        for (v, b) in x.iter_mut().zip(self.bands.iter_mut()) {
            let part = b.process(*v);
            *v -= take * part;
        }
    }
}
