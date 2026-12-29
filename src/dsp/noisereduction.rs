use super::fft::RealFft;
use super::filters::Biquad;
use super::{db_to_lin, fast_exp2, fast_log2, mean, pow_to_db, time_coef};
use crate::config::NoiseReductionCfg;
use std::f32::consts::{LN_2, LOG2_E};

const FRAME_SECONDS: f32 = 0.02;
const OVERLAP: usize = 4;
const PERIODOGRAM_TAU: f32 = 0.076;
const NOISE_TAU: f32 = 0.049;
const SUBWINDOWS: usize = 8;
const MINIMUM_SPAN_SECONDS: f32 = 1.2;
const MINIMUM_BIAS: f32 = 1.66;
const FLOOR_SHARE: f32 = 0.5;
const GAMMA0: f32 = 4.6;
const GAMMA1: f32 = 3.0;
const ZETA0: f32 = 1.67;
const PRIOR_WEIGHT: f32 = 0.98;
const PRIOR_MIN: f32 = 0.003;
const MAX_ABSENCE: f32 = 0.95;
const FALL_RATIO: f32 = 3.0;
const FALL_RATE: f32 = 0.3;
const MAX_EXPONENT: f32 = 40.0;
const SILENT_VAD: f32 = 0.3;
const SILENT_PRESENCE: f32 = 0.5;
const WARMUP_SECONDS: f32 = 0.25;
const LATE_SECONDS: f32 = 0.05;
const START_T60: f32 = 0.5;
const MIN_T60: f32 = 0.15;
const MAX_T60: f32 = 1.5;
const MIN_DECAY_SECONDS: f32 = 0.08;
const MIN_DECAY_DB: f32 = 12.0;
const DECAY_SLACK_DB: f32 = 0.3;
const DECAY_ABOVE_NOISE_DB: f32 = 4.0;
const T60_LEARN_UP: f32 = 0.25;
const T60_LEARN_DOWN: f32 = 0.08;
const DECAY_BAND_HZ: (f32, f32) = (300.0, 4000.0);
const REVERB_FLOOR_DB: f32 = 25.0;
const MAX_NOISE_DB: f32 = 40.0;
const MAINS: [f32; 2] = [50.0, 60.0];
const HUM_HARMONICS: usize = 8;
const DETECT_HARMONICS: [f32; 3] = [2.0, 3.0, 4.0];

fn expint(x: f32) -> f32 {
    if x < 1.0 {
        let x = x.max(1e-7);
        -std::f32::consts::EULER_GAMMA - LN_2 * fast_log2(x) + x * (1.0 - x * (0.25 - x * (1.0 / 18.0 - x / 96.0)))
    } else {
        fast_exp2(-x * LOG2_E) / x * (x * x + 2.334_733 * x + 0.250_621) / (x * x + 3.330_657 * x + 1.681_534)
    }
}

struct MinimumTracker {
    window: Vec<f32>,
    current: Vec<f32>,
    held: Vec<f32>,
    pub minimum: Vec<f32>,
    slot: usize,
}

impl MinimumTracker {
    fn new(bins: usize) -> Self {
        Self { window: vec![f32::MAX; bins * SUBWINDOWS], current: vec![f32::MAX; bins], held: vec![f32::MAX; bins], minimum: vec![f32::MAX; bins], slot: 0 }
    }

    fn adopt(&mut self, old: &MinimumTracker) {
        if self.window.len() == old.window.len() {
            self.window.copy_from_slice(&old.window);
            self.current.copy_from_slice(&old.current);
            self.held.copy_from_slice(&old.held);
            self.minimum.copy_from_slice(&old.minimum);
            self.slot = old.slot;
        }
    }

    #[inline]
    fn push(&mut self, k: usize, v: f32) {
        self.current[k] = self.current[k].min(v);
        self.minimum[k] = self.held[k].min(self.current[k]);
    }

    fn close_subwindow(&mut self) {
        let bins = self.current.len();
        let base = self.slot * bins;
        self.window[base..base + bins].copy_from_slice(&self.current);
        self.slot = (self.slot + 1) % SUBWINDOWS;
        for k in 0..bins {
            self.held[k] = (0..SUBWINDOWS).fold(f32::MAX, |m, s| m.min(self.window[s * bins + k]));
            self.current[k] = f32::MAX;
        }
    }
}

#[derive(Clone, Copy)]
struct RoomDecay {
    t60: f32,
    previous_db: f32,
    run_start_db: f32,
    run_frames: u32,
    armed: bool,
}

impl RoomDecay {
    fn new() -> Self {
        Self { t60: START_T60, previous_db: -200.0, run_start_db: -200.0, run_frames: 0, armed: false }
    }

    fn update(&mut self, level_db: f32, noise_db: f32, speaking: bool, hop_s: f32) {
        if speaking {
            self.armed = true;
        }
        let falling = level_db < self.previous_db + DECAY_SLACK_DB && level_db > noise_db + DECAY_ABOVE_NOISE_DB;
        if falling && self.armed && !speaking {
            if self.run_frames == 0 {
                self.run_start_db = self.previous_db;
            }
            self.run_frames += 1;
        } else {
            let seconds = self.run_frames as f32 * hop_s;
            let drop = self.run_start_db - self.previous_db;
            if self.run_frames > 0 && seconds >= MIN_DECAY_SECONDS && drop >= MIN_DECAY_DB {
                let measured = (60.0 * seconds / drop).clamp(MIN_T60, MAX_T60);
                let rate = if measured > self.t60 { T60_LEARN_UP } else { T60_LEARN_DOWN };
                self.t60 += rate * (measured - self.t60);
                self.armed = false;
            }
            self.run_frames = 0;
        }
        self.previous_db = level_db;
    }
}

struct Spectral {
    n: usize,
    hop: usize,
    bins: usize,
    hop_s: f32,
    fft: RealFft,
    window: Vec<f32>,
    frame: Vec<f32>,
    input: Vec<f32>,
    output: Vec<f32>,
    fill: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    power: Vec<f32>,
    smooth: Vec<f32>,
    speech_free: Vec<f32>,
    first: MinimumTracker,
    second: MinimumTracker,
    noise_avg: Vec<f32>,
    noise: Vec<f32>,
    previous_snr: Vec<f32>,
    gain: Vec<f32>,
    presence: Vec<f32>,
    late: Vec<f32>,
    late_pos: usize,
    late_frames: usize,
    room: RoomDecay,
    alpha_s: f32,
    alpha_d: f32,
    subwindow_frames: u32,
    subwindow_count: u32,
    warmup_frames: u32,
    frames: u32,
    noise_floor: f32,
    reverb_floor: f32,
    reverb_amount: f32,
    band: (usize, usize),
    reduction_db: f32,
}

impl Spectral {
    fn new(fs: f32, c: &NoiseReductionCfg) -> Self {
        let n = ((fs * FRAME_SECONDS) as usize).next_power_of_two().max(256);
        let hop = n / OVERLAP;
        let fft = RealFft::new(n);
        let bins = fft.bins();
        let hop_s = hop as f32 / fs;
        let window = (0..n).map(|i| (std::f32::consts::PI * i as f32 / n as f32).sin()).collect();
        let late_frames = ((LATE_SECONDS / hop_s).round() as usize).max(1);
        let bin_hz = fs / n as f32;
        let amount = c.reverb_reduction.clamp(0.0, 1.0);
        Self {
            n,
            hop,
            bins,
            hop_s,
            fft,
            window,
            frame: vec![0.0; n],
            input: vec![0.0; n],
            output: vec![0.0; n],
            fill: 0,
            re: vec![0.0; bins],
            im: vec![0.0; bins],
            power: vec![0.0; bins],
            smooth: vec![0.0; bins],
            speech_free: vec![0.0; bins],
            first: MinimumTracker::new(bins),
            second: MinimumTracker::new(bins),
            noise_avg: vec![0.0; bins],
            noise: vec![0.0; bins],
            previous_snr: vec![1.0; bins],
            gain: vec![1.0; bins],
            presence: vec![0.0; bins],
            late: vec![0.0; bins * late_frames],
            late_pos: 0,
            late_frames,
            room: RoomDecay::new(),
            alpha_s: (-hop_s / PERIODOGRAM_TAU).exp(),
            alpha_d: (-hop_s / NOISE_TAU).exp(),
            subwindow_frames: ((MINIMUM_SPAN_SECONDS / SUBWINDOWS as f32 / hop_s).round() as u32).max(1),
            subwindow_count: 0,
            warmup_frames: (WARMUP_SECONDS / hop_s) as u32,
            frames: 0,
            noise_floor: db_to_lin(-c.noise_reduction_db.clamp(0.0, MAX_NOISE_DB)),
            reverb_floor: db_to_lin(-amount * REVERB_FLOOR_DB),
            reverb_amount: amount,
            band: (((DECAY_BAND_HZ.0 / bin_hz) as usize).max(1), ((DECAY_BAND_HZ.1 / bin_hz) as usize).min(bins - 1)),
            reduction_db: 0.0,
        }
    }

    fn adopt(&mut self, old: &Spectral) {
        if self.n != old.n {
            return;
        }
        self.input.copy_from_slice(&old.input);
        self.output.copy_from_slice(&old.output);
        self.fill = old.fill;
        self.smooth.copy_from_slice(&old.smooth);
        self.speech_free.copy_from_slice(&old.speech_free);
        self.first.adopt(&old.first);
        self.second.adopt(&old.second);
        self.noise_avg.copy_from_slice(&old.noise_avg);
        self.noise.copy_from_slice(&old.noise);
        self.previous_snr.copy_from_slice(&old.previous_snr);
        self.gain.copy_from_slice(&old.gain);
        self.late.copy_from_slice(&old.late);
        self.late_pos = old.late_pos;
        self.room = old.room;
        self.subwindow_count = old.subwindow_count;
        self.frames = old.frames;
    }

    #[inline]
    fn process(&mut self, x: f32, vad: f32) -> f32 {
        self.input[self.n - self.hop + self.fill] = x;
        let y = self.output[self.fill];
        self.fill += 1;
        if self.fill == self.hop {
            self.fill = 0;
            self.run_frame(vad);
        }
        y
    }

    fn analyse(&mut self) {
        for i in 0..self.n {
            self.frame[i] = self.input[i] * self.window[i];
        }
        self.input.copy_within(self.hop.., 0);
        self.fft.forward(&self.frame, &mut self.re, &mut self.im);
        for k in 0..self.bins {
            self.power[k] = self.re[k] * self.re[k] + self.im[k] * self.im[k];
        }
    }

    fn smooth_periodogram(&mut self) {
        let last = self.bins - 1;
        let a = self.alpha_s;
        for k in 0..self.bins {
            let f = 0.25 * self.power[k.saturating_sub(1)] + 0.5 * self.power[k] + 0.25 * self.power[(k + 1).min(last)];
            self.smooth[k] = if self.frames == 0 { f } else { a * self.smooth[k] + (1.0 - a) * f };
            self.first.push(k, self.smooth[k]);
        }
    }

    fn speech_free_periodogram(&mut self) {
        let last = self.bins - 1;
        let a = self.alpha_s;
        let quiet = |k: usize, s: &Self| -> bool {
            let floor = MINIMUM_BIAS * s.first.minimum[k];
            s.power[k] < GAMMA0 * floor && s.smooth[k] < ZETA0 * floor
        };
        for k in 0..self.bins {
            let mut num = 0.0;
            let mut den = 0.0;
            for (j, w) in [(k.saturating_sub(1), 0.25), (k, 0.5), ((k + 1).min(last), 0.25)] {
                if quiet(j, self) {
                    num += w * self.power[j];
                    den += w;
                }
            }
            let f = if den > 0.0 { num / den } else { self.speech_free[k] };
            self.speech_free[k] = if self.frames == 0 { self.smooth[k] } else { a * self.speech_free[k] + (1.0 - a) * f };
            self.second.push(k, self.speech_free[k]);
        }
    }

    fn absence(&self, k: usize) -> f32 {
        let floor = MINIMUM_BIAS * self.second.minimum[k];
        let gamma_min = self.power[k] / floor.max(1e-30);
        let zeta = self.smooth[k] / floor.max(1e-30);
        if zeta >= ZETA0 {
            0.0
        } else if gamma_min <= 1.0 {
            1.0
        } else if gamma_min < GAMMA1 {
            (GAMMA1 - gamma_min) / (GAMMA1 - 1.0)
        } else {
            0.0
        }
    }

    fn run_frame(&mut self, vad: f32) {
        self.analyse();
        self.smooth_periodogram();
        self.speech_free_periodogram();
        let warming = self.frames < self.warmup_frames;
        let silent = vad < SILENT_VAD;
        let decay = (-2.0 * 3.0 * std::f32::consts::LN_10 / self.room.t60 * self.late_frames as f32 * self.hop_s).exp();
        let oldest = self.late_pos * self.bins;
        let mut total_in = 0f32;
        let mut total_out = 0f32;
        let (mut band_level, mut band_noise) = (0f32, 0f32);
        for k in 0..self.bins {
            let p = self.power[k];
            if warming {
                let w = 1.0 / (self.frames + 1) as f32;
                self.noise_avg[k] += w * (self.smooth[k] - self.noise_avg[k]);
                self.noise[k] = self.noise_avg[k];
            }
            let late = self.reverb_amount * decay * self.late[oldest + k];
            let noise = self.noise[k].max(1e-20);
            let interference = noise + late;
            let gamma = p / interference;
            let xi = (PRIOR_WEIGHT * self.previous_snr[k] + (1.0 - PRIOR_WEIGHT) * (gamma - 1.0).max(0.0)).max(PRIOR_MIN);
            let v = (gamma * xi / (1.0 + xi)).min(MAX_EXPONENT);
            let q = self.absence(k).min(MAX_ABSENCE);
            let mut presence = if q <= 0.0 { 1.0 } else { 1.0 / (1.0 + q / (1.0 - q) * (1.0 + xi) * fast_exp2(-v * LOG2_E)) };
            if silent {
                presence = presence.min(SILENT_PRESENCE);
            }
            self.presence[k] = presence;
            let h1 = (xi / (1.0 + xi) * fast_exp2(0.5 * LOG2_E * expint(v))).min(1.0);
            let floor = ((noise * self.noise_floor * self.noise_floor + late * self.reverb_floor * self.reverb_floor) / interference).sqrt();
            let g = fast_exp2(presence * fast_log2(h1) + (1.0 - presence) * fast_log2(floor)).max(floor).min(1.0);
            self.gain[k] = g;
            self.previous_snr[k] = (h1 * h1 * gamma).max(PRIOR_MIN * PRIOR_MIN);
            if !warming {
                let a = self.alpha_d + (1.0 - self.alpha_d) * presence;
                self.noise_avg[k] = a * self.noise_avg[k] + (1.0 - a) * p;
                let local = 0.25 * self.power[k.saturating_sub(1)] + 0.5 * p + 0.25 * self.power[(k + 1).min(self.bins - 1)];
                if local * FALL_RATIO < self.noise[k] {
                    self.noise_avg[k] += FALL_RATE * (local - self.noise_avg[k]);
                }
                self.noise[k] = self.noise_avg[k].max(FLOOR_SHARE * self.second.minimum[k].min(self.first.minimum[k]));
            }
            self.late[oldest + k] = (self.smooth[k] - self.noise[k]).max(0.0);
            if k >= self.band.0 && k <= self.band.1 {
                band_level += self.smooth[k];
                band_noise += self.noise[k];
            }
        }
        self.smooth_gains();
        for k in 0..self.bins {
            let g = self.gain[k];
            total_in += self.power[k];
            total_out += self.power[k] * g * g;
            self.re[k] *= g;
            self.im[k] *= g;
        }
        self.room.update(pow_to_db(band_level), pow_to_db(band_noise), vad > 0.6, self.hop_s);
        self.late_pos = (self.late_pos + 1) % self.late_frames;
        self.frames = self.frames.saturating_add(1);
        self.subwindow_count += 1;
        if self.subwindow_count >= self.subwindow_frames {
            self.subwindow_count = 0;
            self.first.close_subwindow();
            self.second.close_subwindow();
        }
        self.reduction_db = if total_in > 1e-12 { pow_to_db(total_in) - pow_to_db(total_out.max(1e-30)) } else { 0.0 };
        self.synthesise();
    }

    fn smooth_gains(&mut self) {
        let last = self.bins - 1;
        let mut previous = self.gain[0];
        for k in 0..self.bins {
            let current = self.gain[k];
            let next = self.gain[(k + 1).min(last)];
            let p = self.presence[k];
            self.gain[k] = p * current + (1.0 - p) * (previous + current + next) / 3.0;
            previous = current;
        }
    }

    fn synthesise(&mut self) {
        self.fft.inverse(&mut self.re, &mut self.im, &mut self.frame);
        self.output.copy_within(self.hop.., 0);
        let n = self.n;
        self.output[n - self.hop..].fill(0.0);
        let norm = 2.0 / OVERLAP as f32;
        for i in 0..n {
            self.output[i] += self.frame[i] * self.window[i] * norm;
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

    pub fn room_t60(&self) -> f32 {
        if self.enabled {
            self.spectral.first().map_or(0.0, |s| s.room.t60)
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
