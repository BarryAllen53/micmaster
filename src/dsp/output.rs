use super::clipper::Clipper;
use super::limiter::Limiter;
use super::{db_to_lin, scale};
use crate::config::Config;

pub struct OutputStage {
    gain: f32,
    pub clipper: Clipper,
    pub limiter: Limiter,
}

impl OutputStage {
    pub fn new(cfg: &Config, fs: f32, channels: usize) -> Self {
        Self { gain: db_to_lin(cfg.output_gain_db), clipper: Clipper::new(&cfg.clipper, channels), limiter: Limiter::new(fs, &cfg.limiter, channels) }
    }

    pub fn adopt(&mut self, old: &OutputStage) {
        self.clipper.adopt(&old.clipper);
        self.limiter.adopt(&old.limiter);
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        for v in x.iter_mut() {
            if !v.is_finite() {
                *v = 0.0;
            }
        }
        scale(x, self.gain);
        self.clipper.process(x);
        self.limiter.process(x);
    }
}
