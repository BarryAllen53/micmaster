use super::filters::{adopt_all, Biquad};
use super::shaper::{ln_cosh, Shaper};
use crate::config::ExciterCfg;

const BIAS: f64 = 0.08;
const INPUT_GAIN: f64 = 4.0;

pub struct Exciter {
    enabled: bool,
    pre: Vec<Biquad>,
    post: Vec<Biquad>,
    shapers: Vec<Shaper>,
    drive: f64,
    offset: f64,
    norm: f64,
    mix: f32,
}

impl Exciter {
    pub fn new(fs: f32, c: &ExciterCfg, channels: usize) -> Self {
        let drive = c.drive.clamp(0.5, 20.0) as f64;
        let offset = (drive * BIAS).tanh();
        let f = c.frequency.clamp(1000.0, 12000.0);
        Self {
            enabled: c.enabled,
            pre: vec![Biquad::highpass(fs, f, 0.707); channels],
            post: vec![Biquad::highpass(fs, f, 0.707); channels],
            shapers: vec![Shaper::default(); channels],
            drive,
            offset,
            norm: 1.0 / (drive * (1.0 - offset * offset) * INPUT_GAIN),
            mix: c.mix.clamp(0.0, 1.0),
        }
    }

    pub fn adopt(&mut self, old: &Exciter) {
        adopt_all(&mut self.pre, &old.pre);
        adopt_all(&mut self.post, &old.post);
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
        let curve = |h: f64| ((drive * (h * INPUT_GAIN + BIAS)).tanh() - offset) * norm;
        let integral = |h: f64| (ln_cosh(drive * (h * INPUT_GAIN + BIAS)) / (drive * INPUT_GAIN) - offset * h) * norm;
        for (i, v) in x.iter_mut().enumerate() {
            let high = self.pre[i].process(*v);
            let harmonics = self.shapers[i].excess(high, curve, integral);
            *v += self.mix * self.post[i].process(harmonics);
        }
    }
}
