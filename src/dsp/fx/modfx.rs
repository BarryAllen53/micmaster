use super::Delay;
use crate::config::{AutoPanCfg, AutoWahCfg, DoublerCfg, FlangerCfg, PhaserCfg, TranceGateCfg, TremoloCfg, UnderwaterCfg, VibratoCfg};
use crate::dsp::filters::Biquad;
use std::f32::consts::{PI, TAU};

const PHASER_STAGES: usize = 6;
const PHASER_LOW_HZ: f32 = 200.0;
const PHASER_HIGH_HZ: f32 = 3500.0;
const PHASER_STRIDE: u32 = 8;
const WAH_STRIDE: u32 = 16;
const WAH_ATTACK_MS: f32 = 3.0;
const WAH_RELEASE_MS: f32 = 120.0;
const UNDERWATER_STRIDE: u32 = 32;
const PATTERN_STEPS: usize = 16;
const PATTERNS: [u16; 4] = [0b1010_1010_1010_1010, 0b1101_1010_1101_1010, 0b1001_0010_1001_0010, 0b1110_1100_1110_1100];

pub struct Flanger {
    line: Delay,
    phase: f32,
    inc: f32,
    depth: f32,
    feedback: f32,
    mix: f32,
}

impl Flanger {
    pub fn new(fs: f32, c: &FlangerCfg) -> Self {
        let depth = c.depth_ms.clamp(0.1, 8.0) * 0.001 * fs;
        Self {
            line: Delay::new(depth as usize + 6),
            phase: 0.0,
            inc: c.rate_hz.clamp(0.02, 10.0) / fs,
            depth,
            feedback: c.feedback.clamp(0.0, 0.9),
            mix: c.mix.clamp(0.0, 1.0),
        }
    }

    pub fn adopt(&mut self, old: &Flanger) {
        self.phase = old.phase;
        self.line.adopt(&old.line);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.phase = (self.phase + self.inc).fract();
        let wet = self.line.tap_frac(1.5 + self.depth * (0.5 + 0.5 * (TAU * self.phase).sin()));
        self.line.push(x + self.feedback * wet);
        x + self.mix * wet
    }
}

#[derive(Clone, Copy, Default)]
struct AllPass {
    x1: f32,
    y1: f32,
}

impl AllPass {
    #[inline]
    fn process(&mut self, a: f32, x: f32) -> f32 {
        let y = a * x + self.x1 - a * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

pub struct Phaser {
    fs: f32,
    stages: [AllPass; PHASER_STAGES],
    coef: f32,
    phase: f32,
    inc: f32,
    depth: f32,
    feedback: f32,
    last: f32,
    mix: f32,
    tick: u32,
}

impl Phaser {
    pub fn new(fs: f32, c: &PhaserCfg) -> Self {
        Self {
            fs,
            stages: [AllPass::default(); PHASER_STAGES],
            coef: 0.0,
            phase: 0.0,
            inc: c.rate_hz.clamp(0.02, 10.0) / fs,
            depth: c.depth.clamp(0.0, 1.0),
            feedback: c.feedback.clamp(0.0, 0.9),
            last: 0.0,
            mix: c.mix.clamp(0.0, 1.0),
            tick: 0,
        }
    }

    pub fn adopt(&mut self, old: &Phaser) {
        self.stages = old.stages;
        self.phase = old.phase;
        self.last = old.last;
        self.coef = old.coef;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.phase = (self.phase + self.inc).fract();
        if self.tick == 0 {
            let sweep = 0.5 + 0.5 * self.depth * (TAU * self.phase).sin();
            let hz = PHASER_LOW_HZ * (PHASER_HIGH_HZ.min(self.fs * 0.4) / PHASER_LOW_HZ).powf(sweep);
            let t = (PI * hz / self.fs).tan();
            self.coef = (t - 1.0) / (t + 1.0);
        }
        self.tick = (self.tick + 1) % PHASER_STRIDE;
        let mut s = x + self.feedback * self.last;
        for st in &mut self.stages {
            s = st.process(self.coef, s);
        }
        self.last = s;
        x + (s - x) * 0.5 * self.mix
    }
}

pub struct Tremolo {
    phase: f32,
    inc: f32,
    depth: f32,
}

impl Tremolo {
    pub fn new(fs: f32, c: &TremoloCfg) -> Self {
        Self { phase: 0.0, inc: c.rate_hz.clamp(0.1, 30.0) / fs, depth: c.depth.clamp(0.0, 1.0) }
    }

    pub fn adopt(&mut self, old: &Tremolo) {
        self.phase = old.phase;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.phase = (self.phase + self.inc).fract();
        x * (1.0 - self.depth * 0.5 * (1.0 + (TAU * self.phase).sin()))
    }
}

pub struct Vibrato {
    line: Delay,
    phase: f32,
    inc: f32,
    amplitude: f32,
}

impl Vibrato {
    pub fn new(fs: f32, c: &VibratoCfg) -> Self {
        let rate = c.rate_hz.clamp(0.5, 12.0);
        let ratio = (c.depth_cents.clamp(0.0, 100.0) / 1200.0).exp2() - 1.0;
        let amplitude = ratio / (TAU * rate) * fs;
        Self { line: Delay::new((2.0 * amplitude) as usize + 8), phase: 0.0, inc: rate / fs, amplitude }
    }

    pub fn adopt(&mut self, old: &Vibrato) {
        self.phase = old.phase;
        self.line.adopt(&old.line);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.phase = (self.phase + self.inc).fract();
        self.line.push(x);
        self.line.tap_frac(self.amplitude + 2.0 + self.amplitude * (TAU * self.phase).sin())
    }
}

pub struct AutoWah {
    fs: f32,
    filter: Biquad,
    envelope: f32,
    attack: f32,
    release: f32,
    sensitivity: f32,
    low: f32,
    ratio: f32,
    q: f32,
    mix: f32,
    tick: u32,
}

impl AutoWah {
    pub fn new(fs: f32, c: &AutoWahCfg) -> Self {
        let low = c.low_hz.clamp(100.0, 2000.0);
        let high = c.high_hz.clamp(low * 1.2, fs * 0.4);
        Self {
            fs,
            filter: Biquad::bandpass(fs, low, 3.0),
            envelope: 0.0,
            attack: 1.0 - (-1.0 / (WAH_ATTACK_MS * 0.001 * fs)).exp(),
            release: 1.0 - (-1.0 / (WAH_RELEASE_MS * 0.001 * fs)).exp(),
            sensitivity: c.sensitivity.clamp(0.0, 1.0),
            low,
            ratio: high / low,
            q: 2.0 + 8.0 * c.resonance.clamp(0.0, 1.0),
            mix: c.mix.clamp(0.0, 1.0),
            tick: 0,
        }
    }

    pub fn adopt(&mut self, old: &AutoWah) {
        self.filter = old.filter.retuned(&self.filter);
        self.envelope = old.envelope;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let a = x.abs();
        let k = if a > self.envelope { self.attack } else { self.release };
        self.envelope += k * (a - self.envelope);
        if self.tick == 0 {
            let open = 1.0 - (-self.envelope * self.sensitivity * 25.0).exp();
            let hz = self.low * self.ratio.powf(open);
            self.filter = self.filter.retuned(&Biquad::bandpass(self.fs, hz, self.q));
        }
        self.tick = (self.tick + 1) % WAH_STRIDE;
        let wet = self.filter.process(x) * 2.0;
        x * (1.0 - self.mix) + wet * self.mix
    }
}

pub struct TranceGate {
    pattern: u16,
    samples_per_step: f32,
    counter: f32,
    step: usize,
    gate: f32,
    smooth: f32,
    depth: f32,
}

impl TranceGate {
    pub fn new(fs: f32, c: &TranceGateCfg) -> Self {
        let ms = 1.0 + 40.0 * c.smooth.clamp(0.0, 1.0);
        Self {
            pattern: PATTERNS[(c.pattern as usize).min(PATTERNS.len() - 1)],
            samples_per_step: fs / c.rate_hz.clamp(1.0, 32.0),
            counter: 0.0,
            step: 0,
            gate: 1.0,
            smooth: 1.0 - (-1.0 / (ms * 0.001 * fs)).exp(),
            depth: c.depth.clamp(0.0, 1.0),
        }
    }

    pub fn adopt(&mut self, old: &TranceGate) {
        self.counter = old.counter;
        self.step = old.step;
        self.gate = old.gate;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.counter += 1.0;
        if self.counter >= self.samples_per_step {
            self.counter -= self.samples_per_step;
            self.step = (self.step + 1) % PATTERN_STEPS;
        }
        let open = if self.pattern >> (PATTERN_STEPS - 1 - self.step) & 1 == 1 { 1.0 } else { 0.0 };
        self.gate += self.smooth * (open - self.gate);
        x * (1.0 - self.depth * (1.0 - self.gate))
    }
}

pub struct Underwater {
    fs: f32,
    filters: [Biquad; 2],
    line: Delay,
    phase: f32,
    inc: f32,
    wobble_phase: f32,
    wobble_inc: f32,
    muffle: f32,
    wobble: f32,
    amplitude: f32,
    mix: f32,
    tick: u32,
}

impl Underwater {
    pub fn new(fs: f32, c: &UnderwaterCfg) -> Self {
        let muffle = c.muffle_hz.clamp(200.0, 4000.0);
        let wobble = c.wobble.clamp(0.0, 1.0);
        let amplitude = 0.0004 * fs * wobble;
        Self {
            fs,
            filters: [Biquad::lowpass(fs, muffle, 0.8); 2],
            line: Delay::new(2 * amplitude as usize + 8),
            phase: 0.0,
            inc: 1.1 / fs,
            wobble_phase: 0.0,
            wobble_inc: 0.35 / fs,
            muffle,
            wobble,
            amplitude,
            mix: c.mix.clamp(0.0, 1.0),
            tick: 0,
        }
    }

    pub fn adopt(&mut self, old: &Underwater) {
        for (f, o) in self.filters.iter_mut().zip(old.filters.iter()) {
            *f = o.retuned(f);
        }
        self.line.adopt(&old.line);
        self.phase = old.phase;
        self.wobble_phase = old.wobble_phase;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.phase = (self.phase + self.inc).fract();
        self.wobble_phase = (self.wobble_phase + self.wobble_inc).fract();
        if self.tick == 0 {
            let hz = self.muffle * (1.0 + 0.4 * self.wobble * (TAU * self.wobble_phase).sin());
            let next = Biquad::lowpass(self.fs, hz, 0.8);
            for f in &mut self.filters {
                *f = f.retuned(&next);
            }
        }
        self.tick = (self.tick + 1) % UNDERWATER_STRIDE;
        let first = self.filters[0].process(x);
        let dull = self.filters[1].process(first);
        self.line.push(dull);
        let wet = self.line.tap_frac(self.amplitude + 2.0 + self.amplitude * (TAU * self.phase).sin()) * 1.5;
        x + (wet - x) * self.mix
    }
}

pub struct AutoPan {
    phase: f32,
    inc: f32,
    depth: f32,
}

impl AutoPan {
    pub fn new(fs: f32, c: &AutoPanCfg) -> Self {
        Self { phase: 0.0, inc: c.rate_hz.clamp(0.05, 10.0) / fs, depth: c.depth.clamp(0.0, 1.0) }
    }

    pub fn adopt(&mut self, old: &AutoPan) {
        self.phase = old.phase;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.phase = (self.phase + self.inc).fract();
        let position = 0.5 + 0.5 * self.depth * (TAU * self.phase).sin();
        (l * (2.0 * (1.0 - position)).sqrt(), r * (2.0 * position).sqrt())
    }
}

pub struct Doubler {
    left: Delay,
    right: Delay,
    base_left: f32,
    base_right: f32,
    amplitude: f32,
    phase: f32,
    phase_b: f32,
    mix: f32,
    fs: f32,
}

impl Doubler {
    pub fn new(fs: f32, c: &DoublerCfg) -> Self {
        let spread = c.spread_ms.clamp(8.0, 50.0) * 0.001 * fs;
        let amplitude = 0.0012 * fs * c.detune.clamp(0.0, 1.0);
        let size = (spread * 1.4 + 2.0 * amplitude) as usize + 8;
        Self {
            left: Delay::new(size),
            right: Delay::new(size),
            base_left: spread,
            base_right: spread * 1.35,
            amplitude,
            phase: 0.0,
            phase_b: 0.3,
            mix: c.mix.clamp(0.0, 1.0),
            fs,
        }
    }

    pub fn adopt(&mut self, old: &Doubler) {
        self.phase = old.phase;
        self.phase_b = old.phase_b;
        self.left.adopt(&old.left);
        self.right.adopt(&old.right);
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.phase = (self.phase + 0.37 / self.fs).fract();
        self.phase_b = (self.phase_b + 0.53 / self.fs).fract();
        let middle = 0.5 * (l + r);
        self.left.push(middle);
        self.right.push(middle);
        let a = self.left.tap_frac(self.base_left + self.amplitude * (TAU * self.phase).sin());
        let b = self.right.tap_frac(self.base_right + self.amplitude * (TAU * self.phase_b).sin());
        (l + self.mix * a, r + self.mix * b)
    }
}
