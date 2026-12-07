use super::filters::DcBlocker;
use crate::config::SaturationCfg;

const BIAS: f32 = 0.12;

pub struct Saturator {
    enabled: bool,
    drive: f32,
    mix: f32,
    offset: f32,
    norm: f32,
    dc: Vec<DcBlocker>,
}

impl Saturator {
    pub fn new(fs: f32, c: &SaturationCfg, channels: usize) -> Self {
        let drive = c.drive.max(0.1);
        let offset = (drive * BIAS).tanh();
        Self { enabled: c.enabled, drive, mix: c.mix.clamp(0.0, 1.0), offset, norm: 1.0 / (drive * (1.0 - offset * offset)), dc: vec![DcBlocker::new(fs); channels] }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled || self.mix <= 0.0 {
            return;
        }
        for (v, dc) in x.iter_mut().zip(self.dc.iter_mut()) {
            let wet = dc.process(((self.drive * (*v + BIAS)).tanh() - self.offset) * self.norm);
            *v += (wet - *v) * self.mix;
        }
    }
}
