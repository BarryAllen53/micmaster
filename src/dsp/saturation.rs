use super::filters::DcBlocker;
use crate::config::SaturationCfg;

const BIAS: f32 = 0.12;

pub struct Saturator {
    enabled: bool,
    drive: f32,
    mix: f32,
    offset: f32,
    norm: f32,
    dc: DcBlocker,
}

impl Saturator {
    pub fn new(fs: f32, c: &SaturationCfg) -> Self {
        let drive = c.drive.max(0.1);
        let offset = (drive * BIAS).tanh();
        Self { enabled: c.enabled, drive, mix: c.mix.clamp(0.0, 1.0), offset, norm: 1.0 / (drive * (1.0 - offset * offset)), dc: DcBlocker::new(fs) }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if !self.enabled || self.mix <= 0.0 {
            return x;
        }
        let wet = ((self.drive * (x + BIAS)).tanh() - self.offset) * self.norm;
        let wet = self.dc.process(wet);
        x + (wet - x) * self.mix
    }
}
