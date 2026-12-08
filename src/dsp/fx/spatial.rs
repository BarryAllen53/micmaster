use super::Delay;
use crate::config::SpatialCfg;
use std::f32::consts::TAU;

const MAX_ITD_SECONDS: f32 = 0.00066;
const NEAR_HZ: f32 = 18000.0;
const FAR_SHADOW_HZ: f32 = 13000.0;
const BEHIND_SHADOW_HZ: f32 = 11000.0;
const MIN_HZ: f32 = 1500.0;
const BEHIND_LOSS: f32 = 0.25;

pub struct Spatial {
    fs: f32,
    theta: f32,
    step: f32,
    sweep: bool,
    depth: f32,
    front_back: f32,
    itd: f32,
    line: Delay,
    left: f32,
    right: f32,
}

impl Spatial {
    pub fn new(fs: f32, c: &SpatialCfg) -> Self {
        let direction = if c.direction == 1 { -1.0 } else { 1.0 };
        let itd = MAX_ITD_SECONDS * fs;
        Self {
            fs,
            theta: 0.0,
            step: direction * TAU / (c.period_s.clamp(0.5, 120.0) * fs),
            sweep: c.direction == 2,
            depth: c.depth.clamp(0.0, 1.0),
            front_back: c.front_back.clamp(0.0, 1.0),
            itd,
            line: Delay::new(itd as usize + 4),
            left: 0.0,
            right: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &Spatial) {
        self.theta = old.theta;
        self.left = old.left;
        self.right = old.right;
        self.line.adopt(&old.line);
    }

    #[inline]
    fn coef(&self, hz: f32) -> f32 {
        let w = TAU * hz.max(MIN_HZ) / self.fs;
        w / (1.0 + w)
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> (f32, f32) {
        self.theta += self.step;
        if self.theta > TAU {
            self.theta -= TAU;
        } else if self.theta < -TAU {
            self.theta += TAU;
        }
        let side = self.theta.sin() * self.depth;
        let behind = if self.sweep { 0.0 } else { (-self.theta.cos()).max(0.0) * self.front_back };
        self.line.push(x);
        let far_left = side.max(0.0);
        let far_right = (-side).max(0.0);
        let xl = self.line.tap_frac(1.0 + far_left * self.itd) * (0.5 * (1.0 - side)).sqrt();
        let xr = self.line.tap_frac(1.0 + far_right * self.itd) * (0.5 * (1.0 + side)).sqrt();
        let al = self.coef(NEAR_HZ - FAR_SHADOW_HZ * far_left - BEHIND_SHADOW_HZ * behind);
        let ar = self.coef(NEAR_HZ - FAR_SHADOW_HZ * far_right - BEHIND_SHADOW_HZ * behind);
        self.left += al * (xl - self.left);
        self.right += ar * (xr - self.right);
        let loudness = 1.0 - BEHIND_LOSS * behind;
        (self.left * loudness * 1.3, self.right * loudness * 1.3)
    }
}
