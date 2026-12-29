use super::{db_to_lin, lin_to_db, time_coef};
use crate::config::LimiterCfg;
use std::collections::VecDeque;
use std::f64::consts::PI;

const PHASES: usize = 3;
const TAPS: usize = 12;
const CENTER: usize = TAPS / 2 - 1;

fn interpolators() -> [[f32; TAPS]; PHASES] {
    std::array::from_fn(|p| {
        let t = (p + 1) as f64 / (PHASES + 1) as f64;
        let raw: [f64; TAPS] = std::array::from_fn(|k| {
            let d = k as f64 - CENTER as f64 - t;
            let window = 0.5 + 0.5 * (PI * d / (TAPS / 2) as f64).cos();
            (PI * d).sin() / (PI * d) * window
        });
        let sum: f64 = raw.iter().sum();
        raw.map(|v| (v / sum) as f32)
    })
}

pub struct Limiter {
    enabled: bool,
    ceiling: f32,
    release: f32,
    len: usize,
    true_peak: bool,
    channels: usize,
    kernels: [[f32; TAPS]; PHASES],
    history: Vec<[f32; TAPS]>,
    delay: Vec<f32>,
    delay_pos: usize,
    window: Vec<f32>,
    pos: usize,
    minq: VecDeque<(u64, f32)>,
    idx: u64,
    held: f32,
    sum: f64,
    pub gain_reduction_db: f32,
}

impl Limiter {
    pub fn new(fs: f32, c: &LimiterCfg, channels: usize) -> Self {
        let len = ((c.lookahead_ms.max(0.1) * 0.001 * fs) as usize).max(1);
        Self {
            enabled: c.enabled,
            ceiling: db_to_lin(c.ceiling_db.min(0.0)),
            release: time_coef(fs, c.release_ms),
            len,
            true_peak: c.true_peak,
            channels,
            kernels: interpolators(),
            history: vec![[0.0; TAPS]; channels],
            delay: vec![0.0; (len + TAPS - CENTER) * channels],
            delay_pos: 0,
            window: vec![1.0; len],
            pos: 0,
            minq: VecDeque::with_capacity(len + 4),
            idx: 0,
            held: 1.0,
            sum: len as f64,
            gain_reduction_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &Limiter) {
        if self.len != old.len || self.channels != old.channels {
            return;
        }
        self.history.copy_from_slice(&old.history);
        self.delay.copy_from_slice(&old.delay);
        self.delay_pos = old.delay_pos;
        self.window.copy_from_slice(&old.window);
        self.pos = old.pos;
        self.minq.clear();
        self.minq.extend(old.minq.iter().copied());
        self.idx = old.idx;
        self.held = old.held;
        self.sum = old.sum;
    }

    #[inline]
    fn highest(&mut self, x: &[f32]) -> f32 {
        let mut top = 0f32;
        for (h, &v) in self.history.iter_mut().zip(x.iter()) {
            h.copy_within(1.., 0);
            h[TAPS - 1] = v;
            top = top.max(h[CENTER].abs()).max(h[CENTER + 1].abs());
            if self.true_peak {
                for kernel in &self.kernels {
                    top = top.max(h.iter().zip(kernel.iter()).map(|(a, b)| a * b).sum::<f32>().abs());
                }
            }
        }
        top
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let top = self.highest(x);
        let need = if top > self.ceiling { self.ceiling / top } else { 1.0 };
        while matches!(self.minq.back(), Some(&(_, v)) if v >= need) {
            self.minq.pop_back();
        }
        self.minq.push_back((self.idx, need));
        while matches!(self.minq.front(), Some(&(i, _)) if i + (self.len as u64) + 1 < self.idx) {
            self.minq.pop_front();
        }
        self.idx += 1;
        let lowest = self.minq.front().map_or(1.0, |&(_, v)| v);
        self.held = if lowest < self.held { lowest } else { lowest + (self.held - lowest) * self.release };
        self.sum += self.held as f64 - self.window[self.pos] as f64;
        self.window[self.pos] = self.held;
        let g = ((self.sum / self.len as f64) as f32).min(1.0);
        self.pos = (self.pos + 1) % self.len;
        let base = self.delay_pos * self.channels;
        for (slot, v) in self.delay[base..base + self.channels].iter_mut().zip(x.iter_mut()) {
            let delayed = std::mem::replace(slot, *v);
            *v = (delayed * g).clamp(-self.ceiling, self.ceiling);
        }
        self.delay_pos = (self.delay_pos + 1) % (self.delay.len() / self.channels);
        self.gain_reduction_db = 0.0 - lin_to_db(g);
    }
}
