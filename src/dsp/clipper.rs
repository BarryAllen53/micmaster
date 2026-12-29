use super::shaper::{ln_cosh, Shaper};
use super::{db_to_lin, lin_to_db, peak};
use crate::config::ClipperCfg;

pub struct Clipper {
    enabled: bool,
    ceiling: f32,
    knee: f64,
    room: f64,
    shapers: Vec<Shaper>,
    pub reduction_db: f32,
}

impl Clipper {
    pub fn new(c: &ClipperCfg, channels: usize) -> Self {
        let ceiling = db_to_lin(c.ceiling_db.clamp(-12.0, 0.0)) as f64;
        let knee = ceiling * (1.0 - 0.5 * c.softness.clamp(0.0, 1.0) as f64);
        Self { enabled: c.enabled, ceiling: ceiling as f32, knee, room: (ceiling - knee).max(1e-3), shapers: vec![Shaper::default(); channels], reduction_db: 0.0 }
    }

    pub fn adopt(&mut self, old: &Clipper) {
        for (s, o) in self.shapers.iter_mut().zip(old.shapers.iter()) {
            s.adopt(o);
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        self.reduction_db = 0.0;
        if !self.enabled {
            return;
        }
        let (knee, room) = (self.knee, self.room);
        let curve = |v: f64| {
            let a = v.abs();
            if a <= knee {
                v
            } else {
                v.signum() * (knee + room * ((a - knee) / room).tanh())
            }
        };
        let integral = |v: f64| {
            let a = v.abs();
            if a <= knee {
                0.5 * a * a
            } else {
                0.5 * knee * knee + knee * (a - knee) + room * room * ln_cosh((a - knee) / room)
            }
        };
        let before = peak(x);
        for (v, shaper) in x.iter_mut().zip(self.shapers.iter_mut()) {
            *v = (*v + shaper.excess(*v, curve, integral)).clamp(-self.ceiling, self.ceiling);
        }
        if before as f64 > knee {
            self.reduction_db = (lin_to_db(before) - lin_to_db(peak(x))).max(0.0);
        }
    }
}
