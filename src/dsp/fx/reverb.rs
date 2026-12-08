use super::{Delay, Lp1};
use crate::config::ReverbCfg;

const LINES: usize = 8;
const BASE_MS: [f32; LINES] = [29.7, 37.1, 41.1, 43.7, 53.3, 59.9, 67.7, 73.3];
const DIFFUSER_MS: [f32; 4] = [4.2, 6.1, 9.3, 13.7];
const DIFFUSER_GAIN: f32 = 0.6;
const INJECT: [f32; LINES] = [0.5, -0.5, 0.5, -0.5, 0.5, -0.5, 0.5, -0.5];
const MOD_SECONDS: f32 = 0.0003;
const MOD_RATES_HZ: [f32; LINES] = [0.13, 0.17, 0.21, 0.25, 0.29, 0.31, 0.19, 0.23];
const MOD_STRIDE: u32 = 32;
const OUTPUT_GAIN: f32 = 0.5;

fn hadamard(v: &mut [f32; LINES]) {
    let mut h = 1;
    while h < LINES {
        for i in (0..LINES).step_by(h * 2) {
            for j in i..i + h {
                let a = v[j];
                let b = v[j + h];
                v[j] = a + b;
                v[j + h] = a - b;
            }
        }
        h *= 2;
    }
    for x in v.iter_mut() {
        *x *= 0.353_553_4;
    }
}

pub struct Reverb {
    pre: Delay,
    pre_n: usize,
    diffusers: [(Delay, usize); 4],
    lines: [Delay; LINES],
    lens: [usize; LINES],
    gains: [f32; LINES],
    damp: [Lp1; LINES],
    phase: [f32; LINES],
    step: [f32; LINES],
    mod_depth: f32,
    mods: [f32; LINES],
    tick: u32,
}

impl Reverb {
    pub fn new(fs: f32, c: &ReverbCfg) -> Self {
        let size = c.size.clamp(0.2, 3.0);
        let decay = c.decay_s.clamp(0.1, 20.0);
        let ms = |v: f32| ((v * 0.001 * fs).round() as usize).max(2);
        let lens: [usize; LINES] = std::array::from_fn(|i| ms(BASE_MS[i] * size));
        let mod_depth = MOD_SECONDS * fs;
        let pre_n = (c.predelay_ms.clamp(0.0, 250.0) * 0.001 * fs) as usize;
        Self {
            pre: Delay::new(pre_n + 2),
            pre_n: pre_n.max(1),
            diffusers: std::array::from_fn(|i| {
                let n = ms(DIFFUSER_MS[i]);
                (Delay::new(n + 1), n)
            }),
            lines: std::array::from_fn(|i| Delay::new(lens[i] + mod_depth as usize + 4)),
            lens,
            gains: std::array::from_fn(|i| 10f32.powf(-3.0 * lens[i] as f32 / (fs * decay))),
            damp: std::array::from_fn(|_| Lp1::new(fs, c.damping_hz.clamp(500.0, 20000.0))),
            phase: std::array::from_fn(|i| i as f32 * 0.8),
            step: std::array::from_fn(|i| std::f32::consts::TAU * MOD_RATES_HZ[i] * MOD_STRIDE as f32 / fs),
            mod_depth,
            mods: [0.0; LINES],
            tick: 0,
        }
    }

    pub fn adopt(&mut self, old: &Reverb) {
        if self.lens != old.lens || self.pre.len() != old.pre.len() {
            return;
        }
        self.pre.adopt(&old.pre);
        for (d, o) in self.diffusers.iter_mut().zip(old.diffusers.iter()) {
            d.0.adopt(&o.0);
        }
        for (l, o) in self.lines.iter_mut().zip(old.lines.iter()) {
            l.adopt(o);
        }
        for (d, o) in self.damp.iter_mut().zip(old.damp.iter()) {
            d.set_state(o.state());
        }
        self.phase = old.phase;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.tick == 0 {
            for i in 0..LINES {
                self.phase[i] += self.step[i];
                self.mods[i] = self.mod_depth * self.phase[i].sin();
            }
        }
        self.tick = (self.tick + 1) % MOD_STRIDE;
        self.pre.push(0.5 * (l + r));
        let mut x = self.pre.tap(self.pre_n);
        for (d, n) in self.diffusers.iter_mut() {
            let delayed = d.tap(*n);
            let w = x + DIFFUSER_GAIN * delayed;
            d.push(w);
            x = delayed - DIFFUSER_GAIN * w;
        }
        let mut o = [0f32; LINES];
        let mut fed = [0f32; LINES];
        for i in 0..LINES {
            o[i] = self.lines[i].tap_frac(self.lens[i] as f32 + self.mods[i]);
            fed[i] = self.damp[i].process(o[i] * self.gains[i]);
        }
        hadamard(&mut fed);
        for i in 0..LINES {
            self.lines[i].push(x * INJECT[i] + fed[i]);
        }
        ((o[0] - o[2] + o[4] - o[6]) * OUTPUT_GAIN, (o[1] - o[3] + o[5] - o[7]) * OUTPUT_GAIN)
    }
}
