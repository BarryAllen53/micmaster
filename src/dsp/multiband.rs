use super::dynamics::Compressor;
use super::filters::Lr4;
use super::peak;
use crate::config::{CompressorCfg, MasterMultibandCfg, MultibandCfg};

#[derive(Clone)]
struct Allpass {
    lp: Lr4,
    hp: Lr4,
}

#[derive(Clone)]
struct PathFilters {
    lp: Option<Lr4>,
    hp: Option<Lr4>,
    allpasses: Vec<Allpass>,
}

struct BandPath {
    filters: Vec<PathFilters>,
    comp: Compressor,
}

pub struct Multiband {
    enabled: bool,
    paths: Vec<BandPath>,
    rest: Vec<f32>,
    band: Vec<f32>,
    out: Vec<f32>,
}

impl Multiband {
    fn build(fs: f32, enabled: bool, crossovers: &[f32], bands: &[&CompressorCfg], channels: usize) -> Self {
        let mut freqs: Vec<f32> = Vec::with_capacity(crossovers.len());
        for &f in crossovers {
            let floor = freqs.last().map_or(20.0, |p| p * 1.5);
            freqs.push(f.max(floor).min(fs * 0.45));
        }
        let paths = bands
            .iter()
            .enumerate()
            .map(|(i, cfg)| {
                let filters = PathFilters {
                    lp: freqs.get(i).map(|&f| Lr4::lowpass(fs, f)),
                    hp: (i > 0).then(|| Lr4::highpass(fs, freqs[i - 1])),
                    allpasses: freqs.iter().skip(i + 1).map(|&f| Allpass { lp: Lr4::lowpass(fs, f), hp: Lr4::highpass(fs, f) }).collect(),
                };
                BandPath { filters: vec![filters; channels], comp: Compressor::new(fs, cfg) }
            })
            .collect();
        Self { enabled, paths, rest: vec![0.0; channels], band: vec![0.0; channels], out: vec![0.0; channels] }
    }

    pub fn new(fs: f32, c: &MultibandCfg, channels: usize) -> Self {
        Self::build(fs, c.enabled, &[c.low_crossover, c.high_crossover], &[&c.low, &c.mid, &c.high], channels)
    }

    pub fn mastering(fs: f32, c: &MasterMultibandCfg, channels: usize) -> Self {
        Self::build(fs, c.enabled, &[c.crossover_low, c.crossover_mid, c.crossover_high], &[&c.low, &c.low_mid, &c.high_mid, &c.high], channels)
    }

    pub fn max_reduction_db(&self) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        self.paths.iter().fold(0.0, |a, p| a.max(p.comp.gain_reduction_db))
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            return;
        }
        self.rest.copy_from_slice(x);
        self.out.fill(0.0);
        for p in &mut self.paths {
            for ((f, rest), band) in p.filters.iter_mut().zip(self.rest.iter_mut()).zip(self.band.iter_mut()) {
                if let Some(hp) = &mut f.hp {
                    *rest = hp.process(*rest);
                }
                let mut b = match &mut f.lp {
                    Some(lp) => lp.process(*rest),
                    None => *rest,
                };
                for ap in &mut f.allpasses {
                    b = ap.lp.process(b) + ap.hp.process(b);
                }
                *band = b;
            }
            let g = p.comp.gain(peak(&self.band));
            for (o, b) in self.out.iter_mut().zip(self.band.iter()) {
                *o += b * g;
            }
        }
        x.copy_from_slice(&self.out);
    }
}
