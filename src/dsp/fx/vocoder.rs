use crate::config::VocoderCfg;
use crate::dsp::db_to_lin;
use crate::dsp::filters::Biquad;

const BANDS: usize = 16;
const LOW_HZ: f32 = 110.0;
const HIGH_HZ: f32 = 8000.0;
const BAND_Q: f32 = 4.0;
const ATTACK_MS: f32 = 1.5;
const RELEASE_MS: f32 = 18.0;
const CLARITY_HZ: f32 = 5000.0;
const OUTPUT_GAIN: f32 = 6.0;

const MAJOR: [f32; 3] = [1.0, 1.259_921, 1.498_307];
const MINOR: [f32; 3] = [1.0, 1.189_207, 1.498_307];
const UNISON: [f32; 3] = [1.0, 0.0, 0.0];

#[derive(Clone, Copy)]
struct Band {
    a: Biquad,
    b: Biquad,
}

impl Band {
    fn new(fs: f32, f: f32) -> Self {
        Self { a: Biquad::bandpass(fs, f, BAND_Q), b: Biquad::bandpass(fs, f, BAND_Q) }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.b.process(self.a.process(x))
    }
}

#[derive(Clone, Copy)]
struct Osc {
    phase: f32,
    inc: f32,
}

#[inline]
fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

impl Osc {
    #[inline]
    fn saw(&mut self) -> f32 {
        let v = 2.0 * self.phase - 1.0 - blep(self.phase, self.inc);
        self.phase += self.inc;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        v
    }

    #[inline]
    fn square(&mut self) -> f32 {
        let up = 2.0 * self.phase - 1.0 - blep(self.phase, self.inc);
        let shifted = (self.phase + 0.5).fract();
        let down = 2.0 * shifted - 1.0 - blep(shifted, self.inc);
        self.phase += self.inc;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        0.7 * (up - down)
    }
}

pub struct Vocoder {
    modulator: [Band; BANDS],
    carrier: [Band; BANDS],
    envelope: [f32; BANDS],
    attack: f32,
    release: f32,
    clarity_filter: Biquad,
    clarity: f32,
    oscs: [Osc; 3],
    voices: usize,
    square: bool,
    noise: bool,
    seed: u32,
    mix: f32,
    gain: f32,
}

impl Vocoder {
    pub fn new(fs: f32, c: &VocoderCfg) -> Self {
        let top = HIGH_HZ.min(fs * 0.42);
        let ratio = (top / LOW_HZ).powf(1.0 / (BANDS - 1) as f32);
        let centers: [f32; BANDS] = std::array::from_fn(|i| LOW_HZ * ratio.powi(i as i32));
        let band = |i: usize| Band::new(fs, centers[i]);
        let midi = 12.0 * (c.octave.round() + 1.0) + (c.key % 12) as f32;
        let root = 440.0 * 2f32.powf((midi - 69.0) / 12.0);
        let (chord, voices) = match c.carrier {
            2 => (MAJOR, 3),
            3 => (MINOR, 3),
            _ => (UNISON, 1),
        };
        let coef = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * fs)).exp();
        Self {
            modulator: std::array::from_fn(band),
            carrier: std::array::from_fn(band),
            envelope: [0.0; BANDS],
            attack: coef(ATTACK_MS),
            release: coef(RELEASE_MS),
            clarity_filter: Biquad::highpass(fs, CLARITY_HZ.min(fs * 0.4), 0.707),
            clarity: c.clarity.clamp(0.0, 1.0),
            oscs: std::array::from_fn(|i| Osc { phase: i as f32 * 0.31, inc: (root * chord[i] / fs).min(0.45) }),
            voices,
            square: c.carrier == 1,
            noise: c.carrier == 4,
            seed: 0x1234_5678,
            mix: c.mix.clamp(0.0, 1.0),
            gain: db_to_lin(c.level_db) * OUTPUT_GAIN,
        }
    }

    pub fn adopt(&mut self, old: &Vocoder) {
        self.envelope = old.envelope;
        self.modulator = old.modulator;
        self.carrier = old.carrier;
        self.seed = old.seed;
    }

    #[inline]
    fn source(&mut self) -> f32 {
        if self.noise {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            return (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        }
        let mut sum = 0.0;
        for i in 0..self.voices {
            sum += if self.square { self.oscs[i].square() } else { self.oscs[i].saw() };
        }
        sum / (self.voices as f32).sqrt()
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let c = self.source();
        let mut out = 0.0;
        for i in 0..BANDS {
            let m = self.modulator[i].process(x).abs();
            let k = if m > self.envelope[i] { self.attack } else { self.release };
            self.envelope[i] += (m - self.envelope[i]) * k;
            out += self.carrier[i].process(c) * self.envelope[i];
        }
        out = out * self.gain + self.clarity_filter.process(x) * self.clarity * 2.0;
        x + (out - x) * self.mix
    }
}
