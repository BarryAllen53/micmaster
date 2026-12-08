use super::{db_to_lin, lin_to_db};
use crate::config::ClipperCfg;

pub struct Clipper {
    enabled: bool,
    ceiling: f32,
    knee: f32,
    pub reduction_db: f32,
}

impl Clipper {
    pub fn new(c: &ClipperCfg) -> Self {
        let ceiling = db_to_lin(c.ceiling_db.clamp(-12.0, 0.0));
        Self { enabled: c.enabled, ceiling, knee: ceiling * (1.0 - 0.5 * c.softness.clamp(0.0, 1.0)), reduction_db: 0.0 }
    }

    #[inline]
    pub fn shape(&self, x: f32) -> f32 {
        let a = x.abs();
        if a <= self.knee {
            return x;
        }
        let room = (self.ceiling - self.knee).max(1e-6);
        x.signum() * (self.knee + room * ((a - self.knee) / room).tanh())
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let mut worst = 0.0f32;
        for v in x.iter_mut() {
            let y = self.shape(*v);
            if y != *v {
                worst = worst.max(lin_to_db(v.abs()) - lin_to_db(y.abs()));
            }
            *v = y;
        }
        self.reduction_db = worst;
    }
}
