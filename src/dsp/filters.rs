use crate::config::{EqBand, EqKind};
use std::f64::consts::PI;

#[derive(Clone, Copy)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn from_raw(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, z1: 0.0, z2: 0.0 }
    }

    fn prep(fs: f32, f: f32, q: f32) -> (f64, f64) {
        let f = (f as f64).clamp(5.0, fs as f64 * 0.49);
        let w0 = 2.0 * PI * f / fs as f64;
        let alpha = w0.sin() / (2.0 * (q as f64).max(0.05));
        (w0.cos(), alpha)
    }

    pub fn lowpass(fs: f32, f: f32, q: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        Self::from_raw((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn highpass(fs: f32, f: f32, q: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        Self::from_raw((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn bandpass(fs: f32, f: f32, q: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        Self::from_raw(a, 0.0, -a, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn notch(fs: f32, f: f32, q: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        Self::from_raw(1.0, -2.0 * c, 1.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn peak(fs: f32, f: f32, q: f32, gain_db: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        let g = 10f64.powf(gain_db as f64 / 40.0);
        Self::from_raw(1.0 + a * g, -2.0 * c, 1.0 - a * g, 1.0 + a / g, -2.0 * c, 1.0 - a / g)
    }

    pub fn low_shelf(fs: f32, f: f32, q: f32, gain_db: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        let g = 10f64.powf(gain_db as f64 / 40.0);
        let s = 2.0 * g.sqrt() * a;
        Self::from_raw(
            g * ((g + 1.0) - (g - 1.0) * c + s),
            2.0 * g * ((g - 1.0) - (g + 1.0) * c),
            g * ((g + 1.0) - (g - 1.0) * c - s),
            (g + 1.0) + (g - 1.0) * c + s,
            -2.0 * ((g - 1.0) + (g + 1.0) * c),
            (g + 1.0) + (g - 1.0) * c - s,
        )
    }

    pub fn high_shelf(fs: f32, f: f32, q: f32, gain_db: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        let g = 10f64.powf(gain_db as f64 / 40.0);
        let s = 2.0 * g.sqrt() * a;
        Self::from_raw(
            g * ((g + 1.0) + (g - 1.0) * c + s),
            -2.0 * g * ((g - 1.0) + (g + 1.0) * c),
            g * ((g + 1.0) + (g - 1.0) * c - s),
            (g + 1.0) - (g - 1.0) * c + s,
            2.0 * ((g - 1.0) - (g + 1.0) * c),
            (g + 1.0) - (g - 1.0) * c - s,
        )
    }

    pub fn from_band(fs: f32, b: &EqBand) -> Self {
        match b.kind {
            EqKind::Peak => Self::peak(fs, b.freq, b.q, b.gain_db),
            EqKind::LowShelf => Self::low_shelf(fs, b.freq, b.q, b.gain_db),
            EqKind::HighShelf => Self::high_shelf(fs, b.freq, b.q, b.gain_db),
            EqKind::LowPass => Self::lowpass(fs, b.freq, b.q),
            EqKind::HighPass => Self::highpass(fs, b.freq, b.q),
        }
    }

    pub fn allpass(fs: f32, f: f32, q: f32) -> Self {
        let (c, a) = Self::prep(fs, f, q);
        Self::from_raw(1.0 - a, -2.0 * c, 1.0 + a, 1.0 + a, -2.0 * c, 1.0 - a)
    }

    pub fn retuned(&self, next: &Biquad) -> Biquad {
        Biquad { z1: self.z1, z2: self.z2, ..*next }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        if self.z1.abs() < 1e-25 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-25 {
            self.z2 = 0.0;
        }
        y as f32
    }
}

pub fn adopt_all(filters: &mut [Biquad], old: &[Biquad]) {
    for (f, o) in filters.iter_mut().zip(old.iter()) {
        *f = o.retuned(f);
    }
}

pub const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

#[derive(Clone, Copy)]
pub struct Lr4 {
    a: Biquad,
    b: Biquad,
}

impl Lr4 {
    pub fn lowpass(fs: f32, f: f32) -> Self {
        Self { a: Biquad::lowpass(fs, f, BUTTERWORTH_Q), b: Biquad::lowpass(fs, f, BUTTERWORTH_Q) }
    }

    pub fn highpass(fs: f32, f: f32) -> Self {
        Self { a: Biquad::highpass(fs, f, BUTTERWORTH_Q), b: Biquad::highpass(fs, f, BUTTERWORTH_Q) }
    }

    pub fn adopt(&mut self, old: &Lr4) {
        self.a = old.a.retuned(&self.a);
        self.b = old.b.retuned(&self.b);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.b.process(self.a.process(x))
    }
}

pub struct Equalizer {
    channels: Vec<Vec<Biquad>>,
}

impl Equalizer {
    pub fn new(fs: f32, bands: &[EqBand], channels: usize) -> Self {
        let one: Vec<Biquad> = bands.iter().filter(|b| b.enabled).map(|b| Biquad::from_band(fs, b)).collect();
        Self { channels: vec![one; channels] }
    }

    pub fn adopt(&mut self, old: &Equalizer) {
        for (bands, before) in self.channels.iter_mut().zip(old.channels.iter()) {
            if bands.len() == before.len() {
                adopt_all(bands, before);
            }
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        for (v, bands) in x.iter_mut().zip(self.channels.iter_mut()) {
            *v = bands.iter_mut().fold(*v, |acc, b| b.process(acc));
        }
    }
}

#[derive(Clone, Copy)]
pub struct DcBlocker {
    x1: f32,
    y1: f32,
    r: f32,
}

impl DcBlocker {
    pub fn new(fs: f32) -> Self {
        Self { x1: 0.0, y1: 0.0, r: 1.0 - (2.0 * std::f32::consts::PI * 10.0 / fs) }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = if y.abs() < 1e-20 { 0.0 } else { y };
        y
    }
}
