use super::filters::Biquad;
use crate::config::ExciterCfg;

const BIAS: f32 = 0.08;

pub struct Exciter {
    enabled: bool,
    pre: Vec<Biquad>,
    post: Vec<Biquad>,
    drive: f32,
    offset: f32,
    norm: f32,
    mix: f32,
}

impl Exciter {
    pub fn new(fs: f32, c: &ExciterCfg, channels: usize) -> Self {
        let drive = c.drive.clamp(0.5, 20.0);
        let offset = (drive * BIAS).tanh();
        let f = c.frequency.clamp(1000.0, 12000.0);
        Self {
            enabled: c.enabled,
            pre: vec![Biquad::highpass(fs, f, 0.707); channels],
            post: vec![Biquad::highpass(fs, f, 0.707); channels],
            drive,
            offset,
            norm: 1.0 / (drive * (1.0 - offset * offset)),
            mix: c.mix.clamp(0.0, 1.0),
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled || self.mix <= 0.0 {
            return;
        }
        for ((v, pre), post) in x.iter_mut().zip(self.pre.iter_mut()).zip(self.post.iter_mut()) {
            let h = pre.process(*v);
            let harmonics = ((self.drive * (h * 4.0 + BIAS)).tanh() - self.offset) * self.norm * 0.25 - h;
            *v += self.mix * post.process(harmonics);
        }
    }
}
