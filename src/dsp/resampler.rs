use std::f64::consts::PI;

const TAPS: usize = 32;
const HALF: usize = TAPS / 2;
const PHASES: usize = 256;

#[inline]
pub fn hermite(h: &[f32; 4], t: f32) -> f32 {
    let c0 = h[1];
    let c1 = 0.5 * (h[2] - h[0]);
    let c2 = h[0] - 2.5 * h[1] + 2.0 * h[2] - 0.5 * h[3];
    let c3 = 0.5 * (h[3] - h[0]) + 1.5 * (h[1] - h[2]);
    ((c3 * t + c2) * t + c1) * t + c0
}

fn blackman(d: f64) -> f64 {
    if d.abs() >= HALF as f64 {
        0.0
    } else {
        let a = PI * d / HALF as f64;
        0.42 + 0.5 * a.cos() + 0.08 * (2.0 * a).cos()
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

fn build_table(cutoff: f64) -> Vec<f32> {
    let mut table = vec![0f32; (PHASES + 1) * TAPS];
    for p in 0..=PHASES {
        let t = p as f64 / PHASES as f64;
        let row: Vec<f64> = (0..TAPS)
            .map(|k| {
                let d = k as f64 - (TAPS - 1) as f64 + HALF as f64 - t;
                cutoff * sinc(cutoff * d) * blackman(d)
            })
            .collect();
        let sum: f64 = row.iter().sum();
        for (k, v) in row.iter().enumerate() {
            table[p * TAPS + k] = (v / sum) as f32;
        }
    }
    table
}

pub struct Resampler {
    channels: usize,
    table: Vec<f32>,
    history: Vec<f32>,
    pos: usize,
    frac: f64,
    scratch: Vec<f32>,
}

impl Resampler {
    pub fn new(in_rate: f32, out_rate: f32, channels: usize) -> Self {
        let ratio = (out_rate / in_rate).min(1.0) as f64;
        let cutoff = if ratio < 0.999 { ratio * 0.91 } else { 0.95 };
        Self { channels, table: build_table(cutoff), history: vec![0.0; 2 * TAPS * channels], pos: 0, frac: 0.0, scratch: vec![0.0; channels] }
    }

    #[inline]
    fn feed(&mut self, frame: &[f32]) {
        for (c, &s) in frame.iter().enumerate().take(self.channels) {
            let base = c * 2 * TAPS;
            self.history[base + self.pos] = s;
            self.history[base + self.pos + TAPS] = s;
        }
        self.pos = (self.pos + 1) % TAPS;
    }

    #[inline]
    fn interpolate(&self, out: &mut [f32]) {
        let phase = self.frac.clamp(0.0, 1.0) * PHASES as f64;
        let p = (phase as usize).min(PHASES - 1);
        let mix = (phase - p as f64) as f32;
        let a = &self.table[p * TAPS..(p + 1) * TAPS];
        let b = &self.table[(p + 1) * TAPS..(p + 2) * TAPS];
        for (c, o) in out.iter_mut().enumerate().take(self.channels) {
            let base = c * 2 * TAPS + self.pos;
            let window = &self.history[base..base + TAPS];
            let mut acc_a = 0f32;
            let mut acc_b = 0f32;
            for k in 0..TAPS {
                acc_a += window[k] * a[k];
                acc_b += window[k] * b[k];
            }
            *o = acc_a + (acc_b - acc_a) * mix;
        }
    }

    pub fn push(&mut self, frame: &[f32], step: f64, mut out: impl FnMut(&[f32])) {
        self.feed(frame);
        let mut scratch = std::mem::take(&mut self.scratch);
        while self.frac < 1.0 {
            self.interpolate(&mut scratch);
            out(&scratch);
            self.frac += step;
        }
        self.scratch = scratch;
        self.frac -= 1.0;
    }

    #[inline]
    pub fn pull(&mut self, step: f64, out: &mut [f32], mut source: impl FnMut(&mut [f32])) {
        while self.frac >= 1.0 {
            let mut scratch = std::mem::take(&mut self.scratch);
            source(&mut scratch);
            self.feed(&scratch);
            self.scratch = scratch;
            self.frac -= 1.0;
        }
        self.interpolate(out);
        self.frac += step;
    }
}
