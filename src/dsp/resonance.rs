use super::fft::Fft;
use crate::config::ResonanceCfg;
use std::f32::consts::TAU;

const OVERLAP: usize = 4;
const LEARN_SECONDS: f32 = 3.0;
const MIN_FRAMES: u32 = 60;
const SLEW: f32 = 0.05;
const WINDOW_SCALE: f32 = 1.0 / 1.5;
const SMOOTH_BINS: usize = 8;
const GAP_BINS: usize = 3;
const GAP_FRACTION: usize = 10;
const SMOOTH_FRACTION: usize = 4;

pub struct Resonance {
    enabled: bool,
    fs: f32,
    n: usize,
    hop: usize,
    channels: usize,
    fft: Fft,
    window: Vec<f32>,
    input: Vec<Vec<f32>>,
    output: Vec<Vec<f32>>,
    count: usize,
    re: Vec<Vec<f32>>,
    im: Vec<Vec<f32>>,
    power: Vec<f32>,
    longterm: Vec<f32>,
    levels: Vec<f32>,
    prefix: Vec<f32>,
    target: Vec<f32>,
    gain_db: Vec<f32>,
    gain: Vec<f32>,
    frames: u32,
    alpha: f32,
    sensitivity: f32,
    depth: f32,
    max_db: f32,
    low_bin: usize,
    high_bin: usize,
    depth_scale: f32,
    pub worst_hz: f32,
    pub worst_db: f32,
}

impl Resonance {
    pub fn new(fs: f32, c: &ResonanceCfg, channels: usize) -> Self {
        let n = ((fs * 0.02) as usize).next_power_of_two().clamp(512, 4096);
        let hop = n / OVERLAP;
        let half = n / 2 + 1;
        let bin = |hz: f32| (hz * n as f32 / fs).round() as usize;
        let high = c.high_hz.clamp(1000.0, fs * 0.45);
        Self {
            enabled: c.enabled,
            fs,
            n,
            hop,
            channels,
            fft: Fft::new(n),
            window: (0..n).map(|j| 0.5 - 0.5 * (TAU * j as f32 / n as f32).cos()).collect(),
            input: vec![vec![0.0; n]; channels],
            output: vec![vec![0.0; 2 * n]; channels],
            count: 0,
            re: vec![vec![0.0; n]; channels],
            im: vec![vec![0.0; n]; channels],
            power: vec![0.0; half],
            longterm: vec![0.0; half],
            levels: vec![0.0; half],
            prefix: vec![0.0; half + 1],
            target: vec![0.0; half],
            gain_db: vec![0.0; half],
            gain: vec![1.0; half],
            frames: 0,
            alpha: hop as f32 / (LEARN_SECONDS * fs),
            sensitivity: c.sensitivity_db.max(0.0),
            depth: c.depth.clamp(0.0, 1.0),
            max_db: c.max_reduction_db.clamp(0.0, 24.0),
            low_bin: bin(c.low_hz.clamp(60.0, 4000.0)).max(2),
            high_bin: bin(high).min(half - 2),
            depth_scale: 1.0,
            worst_hz: 0.0,
            worst_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &Resonance) {
        self.longterm.copy_from_slice(&old.longterm);
        self.gain_db.copy_from_slice(&old.gain_db);
        self.frames = old.frames;
        self.depth_scale = old.depth_scale;
        self.worst_hz = old.worst_hz;
        self.worst_db = old.worst_db;
        if self.n == old.n && self.channels == old.channels {
            self.count = old.count;
            for (a, b) in self.input.iter_mut().zip(old.input.iter()) {
                a.copy_from_slice(b);
            }
            for (a, b) in self.output.iter_mut().zip(old.output.iter()) {
                a.copy_from_slice(b);
            }
        }
    }

    pub fn set_depth_scale(&mut self, scale: f32) {
        self.depth_scale = scale.clamp(0.0, 2.0);
    }

    pub fn learned(&self) -> bool {
        self.frames >= MIN_FRAMES
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], speaking: bool) {
        if !self.enabled {
            return;
        }
        let n = self.n;
        let slot = self.count % n;
        for (ring, v) in self.input.iter_mut().zip(x.iter()) {
            ring[slot] = *v;
        }
        self.count += 1;
        if self.count >= n && self.count.is_multiple_of(self.hop) {
            self.frame(speaking);
        }
        if self.count > n {
            let at = (self.count - 1 - n) % (2 * n);
            for (ring, v) in self.output.iter_mut().zip(x.iter_mut()) {
                *v = ring[at];
                ring[at] = 0.0;
            }
        } else {
            x.iter_mut().for_each(|v| *v = 0.0);
        }
    }

    fn frame(&mut self, speaking: bool) {
        let n = self.n;
        let half = n / 2 + 1;
        self.power.iter_mut().for_each(|v| *v = 0.0);
        for c in 0..self.channels {
            for j in 0..n {
                self.re[c][j] = self.input[c][(self.count + j) % n] * self.window[j];
                self.im[c][j] = 0.0;
            }
            self.fft.run(&mut self.re[c], &mut self.im[c], false);
            for k in 0..half {
                self.power[k] += (self.re[c][k] * self.re[c][k] + self.im[c][k] * self.im[c][k]) / self.channels as f32;
            }
        }
        if speaking {
            let rate = self.alpha.max(1.0 / (self.frames as f32 + 1.0));
            for (l, p) in self.longterm.iter_mut().zip(self.power.iter()) {
                *l += rate * (p - *l);
            }
            self.frames = self.frames.saturating_add(1);
        }
        self.plan(half);
        self.worst_db = 0.0;
        self.worst_hz = 0.0;
        for k in 0..half {
            self.gain_db[k] += (self.target[k] - self.gain_db[k]) * SLEW;
            self.gain[k] = 10f32.powf(-self.gain_db[k] / 20.0);
            if self.gain_db[k] > self.worst_db {
                self.worst_db = self.gain_db[k];
                self.worst_hz = k as f32 * self.fs / n as f32;
            }
        }
        for c in 0..self.channels {
            for k in 0..half {
                let g = self.gain[k];
                self.re[c][k] *= g;
                self.im[c][k] *= g;
                if k > 0 && k < n - k {
                    self.re[c][n - k] *= g;
                    self.im[c][n - k] *= g;
                }
            }
            self.fft.run(&mut self.re[c], &mut self.im[c], true);
            let start = self.count - n;
            for j in 0..n {
                self.output[c][(start + j) % (2 * n)] += self.re[c][j] * self.window[j] * WINDOW_SCALE;
            }
        }
    }

    fn plan(&mut self, half: usize) {
        self.target.iter_mut().for_each(|v| *v = 0.0);
        if self.frames < MIN_FRAMES {
            return;
        }
        for k in 0..half {
            self.levels[k] = 10.0 * (self.longterm[k] + 1e-12).log10();
            self.prefix[k + 1] = self.prefix[k] + self.levels[k];
        }
        let depth = self.depth * self.depth_scale;
        for k in self.low_bin..=self.high_bin {
            let w = SMOOTH_BINS.max(k / SMOOTH_FRACTION);
            let gap = GAP_BINS.max(k / GAP_FRACTION);
            let mean_of = |lo: usize, hi: usize| (self.prefix[hi + 1] - self.prefix[lo]) / (hi + 1 - lo) as f32;
            let left = if k > gap + 1 { mean_of(k.saturating_sub(w), k - gap - 1) } else { f32::MIN };
            let right = if k + gap + 1 < half { mean_of(k + gap + 1, (k + w).min(half - 1)) } else { f32::MIN };
            let envelope = left.max(right);
            self.target[k] = if envelope == f32::MIN { 0.0 } else { ((self.levels[k] - envelope - self.sensitivity) * depth).clamp(0.0, self.max_db) };
        }
        for _ in 0..2 {
            let mut prev = self.target[0];
            for k in 1..half - 1 {
                let here = self.target[k];
                self.target[k] = 0.25 * prev + 0.5 * here + 0.25 * self.target[k + 1];
                prev = here;
            }
        }
    }
}
