use super::dynamics::Compressor;
use super::filters::Lr4;
use crate::config::{CompressorCfg, MasterMultibandCfg, MultibandCfg};

struct Allpass {
    lp: Lr4,
    hp: Lr4,
}

struct BandPath {
    lp: Option<Lr4>,
    hp: Option<Lr4>,
    allpasses: Vec<Allpass>,
    comp: Compressor,
}

pub struct Multiband {
    enabled: bool,
    paths: Vec<BandPath>,
}

impl Multiband {
    fn build(fs: f32, enabled: bool, crossovers: &[f32], bands: &[&CompressorCfg]) -> Self {
        let mut freqs: Vec<f32> = Vec::with_capacity(crossovers.len());
        for &f in crossovers {
            let floor = freqs.last().map_or(20.0, |p| p * 1.5);
            freqs.push(f.max(floor).min(fs * 0.45));
        }
        let paths = bands
            .iter()
            .enumerate()
            .map(|(i, cfg)| BandPath {
                lp: freqs.get(i).map(|&f| Lr4::lowpass(fs, f)),
                hp: (i > 0).then(|| Lr4::highpass(fs, freqs[i - 1])),
                allpasses: freqs.iter().skip(i + 1).map(|&f| Allpass { lp: Lr4::lowpass(fs, f), hp: Lr4::highpass(fs, f) }).collect(),
                comp: Compressor::new(fs, cfg),
            })
            .collect();
        Self { enabled, paths }
    }

    pub fn new(fs: f32, c: &MultibandCfg) -> Self {
        Self::build(fs, c.enabled, &[c.low_crossover, c.high_crossover], &[&c.low, &c.mid, &c.high])
    }

    pub fn mastering(fs: f32, c: &MasterMultibandCfg) -> Self {
        Self::build(fs, c.enabled, &[c.crossover_low, c.crossover_mid, c.crossover_high], &[&c.low, &c.low_mid, &c.high_mid, &c.high])
    }

    pub fn max_reduction_db(&self) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        self.paths.iter().fold(0.0, |a, p| a.max(p.comp.gain_reduction_db))
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if !self.enabled {
            return x;
        }
        let mut rest = x;
        let mut out = 0.0;
        for p in &mut self.paths {
            if let Some(hp) = &mut p.hp {
                rest = hp.process(rest);
            }
            let mut band = match &mut p.lp {
                Some(lp) => lp.process(rest),
                None => rest,
            };
            for ap in &mut p.allpasses {
                band = ap.lp.process(band) + ap.hp.process(band);
            }
            out += p.comp.process(band);
        }
        out
    }
}
