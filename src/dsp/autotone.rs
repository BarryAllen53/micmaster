use super::filters::Biquad;
use super::{mean, time_coef};
use crate::config::AutoToneCfg;

const BANDS: usize = 4;
const TARGETS_DB: [f32; BANDS] = [-3.9, -1.2, -4.5, -9.1];
const MEASURE: [(f32, f32); BANDS] = [(70.0, 200.0), (200.0, 500.0), (2000.0, 5000.0), (6000.0, 12000.0)];
const REFERENCE: (f32, f32) = (500.0, 2000.0);
const WARMUP_SECONDS: f32 = 0.6;

struct Meter {
    hp: Biquad,
    lp: Biquad,
    power: f32,
}

impl Meter {
    fn new(fs: f32, band: (f32, f32)) -> Self {
        Self { hp: Biquad::highpass(fs, band.0, 0.707), lp: Biquad::lowpass(fs, band.1, 0.707), power: 1e-9 }
    }

    #[inline]
    fn measure(&mut self, x: f32, coef: f32, update: bool) {
        let v = self.lp.process(self.hp.process(x));
        if update {
            self.power = coef * self.power + (1.0 - coef) * v * v;
        }
    }
}

pub struct AutoTone {
    enabled: bool,
    fs: f32,
    strength: f32,
    max_db: f32,
    offsets: [f32; BANDS],
    coef: f32,
    meters: [Meter; BANDS],
    reference: Meter,
    voiced_samples: u32,
    warmup: u32,
    filters: Vec<[Biquad; BANDS]>,
    pub corrections_db: [f32; BANDS],
}

fn shape(fs: f32, i: usize, gain_db: f32) -> Biquad {
    match i {
        0 => Biquad::low_shelf(fs, 150.0, 0.7, gain_db),
        1 => Biquad::peak(fs, 330.0, 1.0, gain_db),
        2 => Biquad::peak(fs, 3200.0, 0.9, gain_db),
        _ => Biquad::high_shelf(fs, 9000.0, 0.7, gain_db),
    }
}

impl AutoTone {
    pub fn new(fs: f32, c: &AutoToneCfg, channels: usize) -> Self {
        Self {
            enabled: c.enabled,
            fs,
            strength: c.strength.clamp(0.0, 1.0),
            max_db: c.max_correction_db.abs(),
            offsets: [c.bass_db, c.warmth_db, c.presence_db, c.air_db],
            coef: time_coef(fs, c.speed_ms.max(100.0)),
            meters: MEASURE.map(|b| Meter::new(fs, b)),
            reference: Meter::new(fs, REFERENCE),
            voiced_samples: 0,
            warmup: (WARMUP_SECONDS * fs) as u32,
            filters: vec![[0, 1, 2, 3].map(|i| shape(fs, i, 0.0)); channels],
            corrections_db: [0.0; BANDS],
        }
    }

    pub fn adopt(&mut self, old: &AutoTone) {
        for (m, o) in self.meters.iter_mut().zip(old.meters.iter()) {
            m.power = o.power;
        }
        self.reference.power = old.reference.power;
        self.voiced_samples = old.voiced_samples;
        self.corrections_db = old.corrections_db;
        for (set, before) in self.filters.iter_mut().zip(old.filters.iter()) {
            *set = *before;
        }
        self.update_filters();
    }

    pub fn is_measuring(&self) -> bool {
        self.enabled && self.voiced_samples >= self.warmup
    }

    pub fn detected_db(&self, i: usize) -> f32 {
        10.0 * (self.meters[i].power.max(1e-12) / self.reference.power.max(1e-12)).log10() - TARGETS_DB[i]
    }

    pub fn update(&mut self, boost_room: [f32; BANDS]) {
        if !self.enabled {
            self.corrections_db = [0.0; BANDS];
            return;
        }
        if self.voiced_samples >= self.warmup {
            for i in 0..BANDS {
                let want = ((self.offsets[i] - self.detected_db(i)) * self.strength).clamp(-self.max_db, self.max_db.min(boost_room[i]));
                self.corrections_db[i] += (want - self.corrections_db[i]) * 0.08;
            }
        }
        self.update_filters();
    }

    fn update_filters(&mut self) {
        for i in 0..BANDS {
            let next = shape(self.fs, i, self.corrections_db[i]);
            for set in &mut self.filters {
                set[i] = set[i].retuned(&next);
            }
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], speaking: bool) {
        if !self.enabled {
            return;
        }
        let k = self.coef;
        let m = mean(x);
        self.reference.measure(m, k, speaking);
        for meter in &mut self.meters {
            meter.measure(m, k, speaking);
        }
        if speaking {
            self.voiced_samples = self.voiced_samples.saturating_add(1);
        }
        for (v, set) in x.iter_mut().zip(self.filters.iter_mut()) {
            *v = set.iter_mut().fold(*v, |acc, f| f.process(acc));
        }
    }
}
