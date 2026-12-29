use super::crossover::Crossover;
use super::dynamics::Compressor;
use super::peak;
use crate::config::{CompressorCfg, MasterMultibandCfg, MultibandCfg};

pub struct Multiband {
    enabled: bool,
    split: Crossover,
    comps: Vec<Compressor>,
}

impl Multiband {
    fn build(fs: f32, enabled: bool, crossovers: &[f32], bands: &[&CompressorCfg], channels: usize) -> Self {
        Self { enabled, split: Crossover::new(fs, crossovers, channels), comps: bands.iter().map(|c| Compressor::new(fs, c)).collect() }
    }

    pub fn new(fs: f32, c: &MultibandCfg, channels: usize) -> Self {
        Self::build(fs, c.enabled, &[c.low_crossover, c.high_crossover], &[&c.low, &c.mid, &c.high], channels)
    }

    pub fn mastering(fs: f32, c: &MasterMultibandCfg, channels: usize) -> Self {
        Self::build(fs, c.enabled, &[c.crossover_low, c.crossover_mid, c.crossover_high], &[&c.low, &c.low_mid, &c.high_mid, &c.high], channels)
    }

    pub fn adopt(&mut self, old: &Multiband) {
        self.split.adopt(&old.split);
        for (c, o) in self.comps.iter_mut().zip(old.comps.iter()) {
            c.adopt(o);
        }
    }

    pub fn max_reduction_db(&self) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        self.comps.iter().fold(0.0, |a, c| a.max(c.gain_reduction_db))
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let comps = &mut self.comps;
        self.split.process(x, |i, band| comps[i].gain(peak(band)));
    }
}
