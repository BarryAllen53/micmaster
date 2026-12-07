use super::fft::Fft;
use super::filters::Biquad;
use super::{db_to_lin, mean, pow_to_db, time_coef};
use crate::config::NoiseReductionCfg;

const N: usize = 512;
const HOP: usize = N / 2;
const BINS: usize = N / 2 + 1;
const REVERB_DELAY: usize = 10;
const ASSUMED_REVERB_TIME_S: f32 = 0.5;
const REVERB_FLOOR_DB: f32 = 20.0;
const PRIOR_SMOOTHING: f32 = 0.98;
const WARMUP_FRAMES: u32 = 30;
const SILENT_VAD: f32 = 0.3;
const MAINS: [f32; 2] = [50.0, 60.0];
const HUM_HARMONICS: usize = 8;
const DETECT_HARMONICS: [f32; 3] = [2.0, 3.0, 4.0];

struct Spectral {
    fft: Fft,
    window: Vec<f32>,
    input: Vec<f32>,
    output: Vec<f32>,
    fill: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    smooth: Vec<f32>,
    noise: Vec<f32>,
    prior: Vec<f32>,
    history: Vec<f32>,
    history_pos: usize,
    frames: u32,
    floor: f32,
    reverb_scale: f32,
    reduction_db: f32,
}

impl Spectral {
    fn new(fs: f32, c: &NoiseReductionCfg) -> Self {
        let window = (0..N).map(|i| (std::f32::consts::PI * i as f32 / N as f32).sin()).collect();
        let hop_s = HOP as f32 / fs;
        let decay = 10f32.powf(-6.0 * REVERB_DELAY as f32 * hop_s / ASSUMED_REVERB_TIME_S);
        Self {
            fft: Fft::new(N),
            window,
            input: vec![0.0; N],
            output: vec![0.0; N],
            fill: 0,
            re: vec![0.0; N],
            im: vec![0.0; N],
            smooth: vec![0.0; BINS],
            noise: vec![0.0; BINS],
            prior: vec![0.0; BINS],
            history: vec![0.0; BINS * REVERB_DELAY],
            history_pos: 0,
            frames: 0,
            floor: db_to_lin(-c.noise_reduction_db.abs().max(c.reverb_reduction.clamp(0.0, 1.0) * REVERB_FLOOR_DB)),
            reverb_scale: c.reverb_reduction.clamp(0.0, 1.0) * decay,
            reduction_db: 0.0,
        }
    }

    fn adopt(&mut self, old: &Spectral) {
        self.input.copy_from_slice(&old.input);
        self.output.copy_from_slice(&old.output);
        self.fill = old.fill;
        self.smooth.copy_from_slice(&old.smooth);
        self.noise.copy_from_slice(&old.noise);
        self.prior.copy_from_slice(&old.prior);
        self.history.copy_from_slice(&old.history);
        self.history_pos = old.history_pos;
        self.frames = old.frames;
    }

    #[inline]
    fn process(&mut self, x: f32, vad: f32) -> f32 {
        self.input[N - HOP + self.fill] = x;
        let y = self.output[self.fill];
        self.fill += 1;
        if self.fill == HOP {
            self.fill = 0;
            self.run_frame(vad);
        }
        y
    }

    fn track_noise(&mut self, k: usize, vad: f32) {
        let s = self.smooth[k];
        let n = &mut self.noise[k];
        if self.frames < WARMUP_FRAMES {
            *n = if self.frames == 0 { s } else { 0.8 * *n + 0.2 * s };
        } else if s < *n {
            *n += 0.1 * (s - *n);
        } else if vad < SILENT_VAD {
            let rate = if s < 4.0 * *n { 0.05 } else { 0.005 };
            *n += rate * (s - *n);
        } else {
            *n *= 1.0005;
        }
    }

    fn run_frame(&mut self, vad: f32) {
        for i in 0..N {
            self.re[i] = self.input[i] * self.window[i];
            self.im[i] = 0.0;
        }
        self.input.copy_within(HOP.., 0);
        self.fft.run(&mut self.re, &mut self.im, false);
        let oldest = self.history_pos * BINS;
        let mut total_in = 0f32;
        let mut total_out = 0f32;
        for k in 0..BINS {
            let p = self.re[k] * self.re[k] + self.im[k] * self.im[k];
            self.smooth[k] = 0.7 * self.smooth[k] + 0.3 * p;
            self.track_noise(k, vad);
            let late = self.reverb_scale * self.history[oldest + k];
            self.history[oldest + k] = p;
            let interference = (self.noise[k] + late).max(1e-20);
            let gamma = p / interference;
            let xi = PRIOR_SMOOTHING * self.prior[k] + (1.0 - PRIOR_SMOOTHING) * (gamma - 1.0).max(0.0);
            let g = (xi / (1.0 + xi)).max(self.floor);
            self.prior[k] = g * g * gamma;
            total_in += p;
            total_out += p * g * g;
            self.re[k] *= g;
            self.im[k] *= g;
            if k > 0 && k < N / 2 {
                self.re[N - k] *= g;
                self.im[N - k] *= g;
            }
        }
        self.history_pos = (self.history_pos + 1) % REVERB_DELAY;
        self.frames = self.frames.saturating_add(1);
        self.reduction_db = if total_in > 1e-12 { pow_to_db(total_in) - pow_to_db(total_out) } else { 0.0 };
        self.fft.run(&mut self.re, &mut self.im, true);
        self.output.copy_within(HOP.., 0);
        self.output[N - HOP..].fill(0.0);
        for i in 0..N {
            self.output[i] += self.re[i] * self.window[i];
        }
    }
}

struct HumRemover {
    detectors: [[Biquad; 3]; 2],
    detector_power: [f32; 2],
    band: [Biquad; 2],
    band_power: f32,
    power_coef: f32,
    notches: Vec<[[Biquad; HUM_HARMONICS]; 2]>,
    active: Option<usize>,
    wanted: Option<usize>,
    depth: f32,
    depth_coef: f32,
}

impl HumRemover {
    fn new(fs: f32, channels: usize) -> Self {
        Self {
            detectors: std::array::from_fn(|m| std::array::from_fn(|h| Biquad::bandpass(fs, MAINS[m] * DETECT_HARMONICS[h], 30.0))),
            detector_power: [0.0; 2],
            band: [Biquad::highpass(fs, 70.0, 0.707), Biquad::lowpass(fs, 300.0, 0.707)],
            band_power: 0.0,
            power_coef: time_coef(fs, 400.0),
            notches: vec![std::array::from_fn(|m| std::array::from_fn(|h| Biquad::notch(fs, MAINS[m] * (h + 1) as f32, 12.0 * (h + 1) as f32))); channels],
            active: None,
            wanted: None,
            depth: 0.0,
            depth_coef: time_coef(fs, 150.0),
        }
    }

    fn adopt(&mut self, old: &HumRemover) {
        self.detector_power = old.detector_power;
        self.band_power = old.band_power;
        self.active = old.active;
        self.wanted = old.wanted;
        self.depth = old.depth;
        if self.notches.len() == old.notches.len() {
            self.notches.clone_from(&old.notches);
        }
    }

    fn detected_hz(&self) -> f32 {
        match self.active {
            Some(m) if self.depth > 0.5 => MAINS[m],
            _ => 0.0,
        }
    }

    fn detect(&mut self, x: f32) {
        let k = self.power_coef;
        for (m, set) in self.detectors.iter_mut().enumerate() {
            let p: f32 = set
                .iter_mut()
                .map(|f| {
                    let v = f.process(x);
                    v * v
                })
                .sum();
            self.detector_power[m] = k * self.detector_power[m] + (1.0 - k) * p;
        }
        let low_cut = self.band[0].process(x);
        let b = self.band[1].process(low_cut);
        self.band_power = k * self.band_power + (1.0 - k) * b * b;
        let [p50, p60] = self.detector_power;
        let audible = pow_to_db(self.band_power) > -85.0;
        self.wanted = if !audible {
            self.wanted
        } else if p50 > 0.3 * self.band_power && p50 > 3.0 * p60 {
            Some(0)
        } else if p60 > 0.3 * self.band_power && p60 > 3.0 * p50 {
            Some(1)
        } else if p50.max(p60) < 0.1 * self.band_power {
            None
        } else {
            self.wanted
        };
    }

    #[inline]
    fn process(&mut self, x: &mut [f32], silent: bool) {
        if silent {
            self.detect(mean(x));
        }
        let target = if self.wanted.is_some() && self.wanted == self.active { 1.0 } else { 0.0 };
        self.depth = self.depth_coef * self.depth + (1.0 - self.depth_coef) * target;
        if self.wanted != self.active && self.depth < 1e-3 {
            self.active = self.wanted;
            self.depth = 0.0;
        }
        if let Some(m) = self.active {
            for (v, set) in x.iter_mut().zip(self.notches.iter_mut()) {
                let notched = set[m].iter_mut().fold(*v, |acc, f| f.process(acc));
                *v += self.depth * (notched - *v);
            }
        }
    }
}

pub struct NoiseReducer {
    enabled: bool,
    hum_enabled: bool,
    hum: HumRemover,
    spectral: Vec<Spectral>,
}

impl NoiseReducer {
    pub fn new(fs: f32, c: &NoiseReductionCfg, channels: usize) -> Self {
        Self { enabled: c.enabled, hum_enabled: c.hum_removal, hum: HumRemover::new(fs, channels), spectral: (0..channels).map(|_| Spectral::new(fs, c)).collect() }
    }

    pub fn adopt(&mut self, old: &NoiseReducer) {
        self.hum.adopt(&old.hum);
        for (s, o) in self.spectral.iter_mut().zip(old.spectral.iter()) {
            s.adopt(o);
        }
    }

    pub fn reduction_db(&self) -> f32 {
        if self.enabled {
            self.spectral.iter().fold(0.0, |a, s| a.max(s.reduction_db))
        } else {
            0.0
        }
    }

    pub fn hum_hz(&self) -> f32 {
        if self.enabled && self.hum_enabled {
            self.hum.detected_hz()
        } else {
            0.0
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], vad: f32) {
        if !self.enabled {
            return;
        }
        if self.hum_enabled {
            self.hum.process(x, vad < SILENT_VAD);
        }
        for (v, s) in x.iter_mut().zip(self.spectral.iter_mut()) {
            *v = s.process(*v, vad);
        }
    }
}
