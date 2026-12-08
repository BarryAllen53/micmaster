use super::{Delay, Lp1};
use crate::config::{BassCfg, ChorusCfg, EchoCfg, RobotCfg, TelephoneCfg};
use crate::dsp::db_to_lin;
use crate::dsp::filters::Biquad;
use std::f32::consts::TAU;

pub struct Bass {
    shelf: Biquad,
    body: Biquad,
    tone: [Biquad; 3],
    harmonics: f32,
}

impl Bass {
    pub fn new(fs: f32, c: &BassCfg) -> Self {
        let f = c.frequency.clamp(30.0, 400.0);
        let level = c.level_db.clamp(0.0, 24.0);
        Self {
            shelf: Biquad::low_shelf(fs, f, 0.7, level),
            body: Biquad::peak(fs, f * 0.7, 1.0, level * 0.4),
            tone: [Biquad::lowpass(fs, f * 1.5, 0.707), Biquad::highpass(fs, f * 1.8, 0.707), Biquad::lowpass(fs, f * 8.0, 0.707)],
            harmonics: c.harmonics.clamp(0.0, 1.0) * db_to_lin(level * 0.5),
        }
    }

    pub fn adopt(&mut self, old: &Bass) {
        self.shelf = old.shelf.retuned(&self.shelf);
        self.body = old.body.retuned(&self.body);
        for (t, o) in self.tone.iter_mut().zip(old.tone.iter()) {
            *t = o.retuned(t);
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let low = self.tone[0].process(x);
        let rich = (low * 4.0).tanh() * 0.25;
        let high = self.tone[1].process(rich);
        let h = self.tone[2].process(high);
        self.body.process(self.shelf.process(x)) + h * self.harmonics
    }
}

pub struct Robot {
    phase: f32,
    inc: f32,
    depth: f32,
    comb: Delay,
    comb_n: usize,
    feedback: f32,
    mix: f32,
}

impl Robot {
    pub fn new(fs: f32, c: &RobotCfg) -> Self {
        let n = ((0.004 * fs) as usize).max(2);
        Self {
            phase: 0.0,
            inc: TAU * c.carrier_hz.clamp(10.0, 1000.0) / fs,
            depth: c.depth.clamp(0.0, 1.0),
            comb: Delay::new(n + 1),
            comb_n: n,
            feedback: c.metallic.clamp(0.0, 0.85),
            mix: c.mix.clamp(0.0, 1.0),
        }
    }

    pub fn adopt(&mut self, old: &Robot) {
        self.phase = old.phase;
        self.comb.adopt(&old.comb);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.phase += self.inc;
        if self.phase > TAU {
            self.phase -= TAU;
        }
        let ring = x * (1.0 - self.depth + self.depth * self.phase.sin());
        let y = ring + self.feedback * self.comb.tap(self.comb_n);
        self.comb.push(y);
        let wet = y * (1.0 - self.feedback * 0.5);
        x + (wet - x) * self.mix
    }
}

const STYLES: [(f32, f32, f32); 4] = [(350.0, 3300.0, 1.0), (200.0, 4500.0, 0.6), (600.0, 3800.0, 1.4), (450.0, 3000.0, 1.8)];

pub struct Telephone {
    high: [Biquad; 2],
    low: [Biquad; 2],
    drive: f32,
    norm: f32,
    mix: f32,
}

impl Telephone {
    pub fn new(fs: f32, c: &TelephoneCfg) -> Self {
        let (hp, lp, push) = STYLES[(c.style as usize).min(STYLES.len() - 1)];
        let drive = 1.0 + 6.0 * c.drive.clamp(0.0, 1.0) * push;
        Self {
            high: [Biquad::highpass(fs, hp, 0.707); 2],
            low: [Biquad::lowpass(fs, lp.min(fs * 0.45), 0.707); 2],
            drive,
            norm: 0.7 / drive.tanh(),
            mix: c.mix.clamp(0.0, 1.0),
        }
    }

    pub fn adopt(&mut self, old: &Telephone) {
        for (h, o) in self.high.iter_mut().zip(old.high.iter()) {
            *h = o.retuned(h);
        }
        for (l, o) in self.low.iter_mut().zip(old.low.iter()) {
            *l = o.retuned(l);
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let a = self.high[0].process(x);
        let b = self.high[1].process(a);
        let c = self.low[0].process(b);
        let band = self.low[1].process(c);
        let wet = (band * self.drive).tanh() * self.norm;
        x + (wet - x) * self.mix
    }
}

pub struct Chorus {
    left: Delay,
    right: Delay,
    phase: f32,
    inc: f32,
    base: f32,
    depth: f32,
    mix: f32,
}

impl Chorus {
    pub fn new(fs: f32, c: &ChorusCfg) -> Self {
        let depth = c.depth_ms.clamp(0.1, 15.0) * 0.001 * fs;
        let base = 0.018 * fs;
        let size = (base + depth) as usize + 4;
        Self { left: Delay::new(size), right: Delay::new(size), phase: 0.0, inc: c.rate_hz.clamp(0.05, 8.0) / fs, base, depth, mix: c.mix.clamp(0.0, 1.0) }
    }

    pub fn adopt(&mut self, old: &Chorus) {
        self.phase = old.phase;
        self.left.adopt(&old.left);
        self.right.adopt(&old.right);
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.phase = (self.phase + self.inc).fract();
        self.left.push(l);
        self.right.push(r);
        let tap = |line: &Delay, offset: f32| line.tap_frac(self.base + self.depth * (TAU * (self.phase + offset)).sin());
        let wl = 0.5 * (tap(&self.left, 0.0) + tap(&self.left, 0.5));
        let wr = 0.5 * (tap(&self.right, 0.25) + tap(&self.right, 0.75));
        (l + wl * self.mix, r + wr * self.mix)
    }
}

pub struct Echo {
    left: Delay,
    right: Delay,
    n: usize,
    feedback: f32,
    tone_l: Lp1,
    tone_r: Lp1,
    mix: f32,
    ping_pong: bool,
}

impl Echo {
    pub fn new(fs: f32, c: &EchoCfg) -> Self {
        let n = ((c.time_ms.clamp(20.0, 2000.0) * 0.001 * fs) as usize).max(2);
        Self {
            left: Delay::new(n + 2),
            right: Delay::new(n + 2),
            n,
            feedback: c.feedback.clamp(0.0, 0.92),
            tone_l: Lp1::new(fs, c.tone_hz.clamp(500.0, 20000.0)),
            tone_r: Lp1::new(fs, c.tone_hz.clamp(500.0, 20000.0)),
            mix: c.mix.clamp(0.0, 1.0),
            ping_pong: c.ping_pong,
        }
    }

    pub fn adopt(&mut self, old: &Echo) {
        if self.n != old.n {
            return;
        }
        self.left.adopt(&old.left);
        self.right.adopt(&old.right);
        self.tone_l.set_state(old.tone_l.state());
        self.tone_r.set_state(old.tone_r.state());
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let el = self.left.tap(self.n);
        let er = self.right.tap(self.n);
        let fl = self.tone_l.process(el) * self.feedback;
        let fr = self.tone_r.process(er) * self.feedback;
        if self.ping_pong {
            self.left.push(0.5 * (l + r) + fr);
            self.right.push(fl);
        } else {
            self.left.push(l + fl);
            self.right.push(r + fr);
        }
        (l + el * self.mix, r + er * self.mix)
    }
}
