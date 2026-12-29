use super::filters::DcBlocker;
use super::shaper::{ln_cosh, Shaper};
use crate::config::SaturationCfg;

const BIAS: f64 = 0.12;

pub struct Saturator {
    enabled: bool,
    drive: f64,
    mix: f32,
    offset: f64,
    norm: f64,
    dc: Vec<DcBlocker>,
    shapers: Vec<Shaper>,
}

impl Saturator {
    pub fn new(fs: f32, c: &SaturationCfg, channels: usize) -> Self {
        let drive = c.drive.max(0.1) as f64;
        let offset = (drive * BIAS).tanh();
        Self {
            enabled: c.enabled,
            drive,
            mix: c.mix.clamp(0.0, 1.0),
            offset,
            norm: 1.0 / (drive * (1.0 - offset * offset)),
            dc: vec![DcBlocker::new(fs); channels],
            shapers: vec![Shaper::default(); channels],
        }
    }

    pub fn adopt(&mut self, old: &Saturator) {
        for (d, o) in self.dc.iter_mut().zip(old.dc.iter()) {
            *d = *o;
        }
        for (s, o) in self.shapers.iter_mut().zip(old.shapers.iter()) {
            s.adopt(o);
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled || self.mix <= 0.0 {
            return;
        }
        let (drive, offset, norm) = (self.drive, self.offset, self.norm);
        let curve = |v: f64| ((drive * (v + BIAS)).tanh() - offset) * norm;
        let integral = |v: f64| (ln_cosh(drive * (v + BIAS)) / drive - offset * v) * norm;
        for ((v, dc), shaper) in x.iter_mut().zip(self.dc.iter_mut()).zip(self.shapers.iter_mut()) {
            let added = shaper.excess(*v, curve, integral);
            *v += self.mix * dc.process(added);
        }
    }
}
