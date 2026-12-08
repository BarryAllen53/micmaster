use crate::config::AutotuneCfg;
use crate::dsp::filters::Biquad;
use std::f32::consts::PI;

pub const SCALE_NAMES: &[&str] = &[
    "Chromatic (every note)",
    "Major",
    "Natural minor",
    "Harmonic minor",
    "Major pentatonic",
    "Minor pentatonic",
    "Blues",
    "Dorian",
    "Mixolydian",
    "Whole tone",
];

const SCALE_STEPS: [&[u8]; 10] = [
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    &[0, 2, 4, 5, 7, 9, 11],
    &[0, 2, 3, 5, 7, 8, 10],
    &[0, 2, 3, 5, 7, 8, 11],
    &[0, 2, 4, 7, 9],
    &[0, 3, 5, 7, 10],
    &[0, 3, 5, 6, 7, 10],
    &[0, 2, 3, 5, 7, 9, 10],
    &[0, 2, 4, 5, 7, 9, 10],
    &[0, 2, 4, 6, 8, 10],
];

const MIN_HZ: f32 = 70.0;
const MAX_HZ: f32 = 900.0;
const DETECT_RATE: f32 = 12000.0;
const WINDOW: usize = 256;
const THRESHOLD: f32 = 0.15;
const FALLBACK_THRESHOLD: f32 = 0.3;
const GATE_RMS: f32 = 0.004;
const HOP_SECONDS: f32 = 0.008;
const MISSES_TO_UNVOICE: u32 = 3;
const LAG_SECONDS: f32 = 0.036;
const UNVOICED_HALF_SECONDS: f32 = 0.006;
const HISTORY: usize = 1024;

struct Yin {
    decim: usize,
    fd: f32,
    tau_min: usize,
    tau_max: usize,
    lp: [Biquad; 2],
    phase: usize,
    hist: Vec<f32>,
    pos: usize,
    hop: usize,
    since: usize,
    frame: Vec<f32>,
    diff: Vec<f32>,
    recent: [f32; 3],
    misses: u32,
    f0: f32,
}

impl Yin {
    fn new(fs: f32) -> Self {
        let decim = ((fs / DETECT_RATE).round() as usize).max(1);
        let fd = fs / decim as f32;
        let tau_min = (fd / MAX_HZ).ceil() as usize;
        let tau_max = (fd / MIN_HZ).floor() as usize;
        Self {
            decim,
            fd,
            tau_min,
            tau_max,
            lp: [Biquad::lowpass(fs, 0.38 * fd, 0.707); 2],
            phase: 0,
            hist: vec![0.0; HISTORY],
            pos: 0,
            hop: (HOP_SECONDS * fs) as usize,
            since: 0,
            frame: vec![0.0; WINDOW + tau_max + 1],
            diff: vec![0.0; tau_max + 2],
            recent: [0.0; 3],
            misses: 0,
            f0: 0.0,
        }
    }

    fn adopt(&mut self, old: &Yin) {
        self.lp = old.lp;
        self.phase = old.phase;
        self.hist.copy_from_slice(&old.hist);
        self.pos = old.pos;
        self.since = old.since;
        self.recent = old.recent;
        self.misses = old.misses;
        self.f0 = old.f0;
    }

    #[inline]
    fn push(&mut self, x: f32) {
        let first = self.lp[0].process(x);
        let y = self.lp[1].process(first);
        self.phase += 1;
        if self.phase == self.decim {
            self.phase = 0;
            self.hist[self.pos] = y;
            self.pos = (self.pos + 1) % HISTORY;
        }
        self.since += 1;
        if self.since >= self.hop {
            self.since = 0;
            self.update();
        }
    }

    fn update(&mut self) {
        match self.estimate() {
            Some(f) => {
                self.misses = 0;
                self.recent = [self.recent[1], self.recent[2], f];
                let mut sorted = self.recent;
                sorted.sort_by(|a, b| a.total_cmp(b));
                self.f0 = if self.recent[0] > 0.0 { sorted[1] } else { f };
            }
            None => {
                self.misses += 1;
                if self.misses >= MISSES_TO_UNVOICE {
                    self.f0 = 0.0;
                    self.recent = [0.0; 3];
                }
            }
        }
    }

    fn estimate(&mut self) -> Option<f32> {
        let n = WINDOW + self.tau_max;
        for i in 0..n {
            self.frame[i] = self.hist[(self.pos + HISTORY - n + i) % HISTORY];
        }
        let energy: f32 = self.frame[self.tau_max..n].iter().map(|v| v * v).sum::<f32>() / WINDOW as f32;
        if energy.sqrt() < GATE_RMS {
            return None;
        }
        let tau_max = self.tau_max;
        for tau in 1..=tau_max {
            let mut s = 0.0;
            for j in 0..WINDOW {
                let e = self.frame[j] - self.frame[j + tau];
                s += e * e;
            }
            self.diff[tau] = s;
        }
        let mut running = 0.0;
        self.diff[0] = 1.0;
        for tau in 1..=tau_max {
            running += self.diff[tau];
            self.diff[tau] = if running > 0.0 { self.diff[tau] * tau as f32 / running } else { 1.0 };
        }
        let cm = &self.diff;
        let mut found = 0;
        let mut tau = self.tau_min;
        while tau < tau_max {
            if cm[tau] < THRESHOLD {
                while tau + 1 < tau_max && cm[tau + 1] < cm[tau] {
                    tau += 1;
                }
                found = tau;
                break;
            }
            tau += 1;
        }
        if found == 0 {
            let (best, value) = (self.tau_min..tau_max).map(|t| (t, cm[t])).fold((0, f32::MAX), |a, b| if b.1 < a.1 { b } else { a });
            if value < FALLBACK_THRESHOLD {
                found = best;
            }
        }
        if found < 2 || found >= tau_max {
            return None;
        }
        let (a, b, c) = (cm[found - 1], cm[found], cm[found + 1]);
        let denom = a - 2.0 * b + c;
        let offset = if denom.abs() > 1e-9 { (0.5 * (a - c) / denom).clamp(-1.0, 1.0) } else { 0.0 };
        Some(self.fd / (found as f32 + offset))
    }
}

pub struct Tuner {
    quantize: bool,
    allowed: [bool; 12],
    strength: f32,
    retune_s: f32,
    humanize: f32,
    transpose: f32,
    center: f32,
    has_center: bool,
    note: f32,
    has_note: bool,
    applied: f32,
    pub detected: f32,
    pub target: f32,
}

impl Tuner {
    pub fn autotune(c: &AutotuneCfg) -> Self {
        let mut allowed = [false; 12];
        for step in SCALE_STEPS[(c.scale as usize).min(SCALE_STEPS.len() - 1)] {
            allowed[(c.key as usize % 12 + *step as usize) % 12] = true;
        }
        Self {
            quantize: true,
            allowed,
            strength: c.strength.clamp(0.0, 1.0),
            retune_s: c.retune_ms.max(0.0) * 0.001,
            humanize: c.humanize.clamp(0.0, 1.0),
            transpose: c.transpose,
            center: 0.0,
            has_center: false,
            note: 0.0,
            has_note: false,
            applied: 0.0,
            detected: 0.0,
            target: 0.0,
        }
    }

    pub fn transpose(semitones: f32) -> Self {
        Self { quantize: false, transpose: semitones, ..Self::autotune(&AutotuneCfg::default()) }
    }

    fn adopt(&mut self, old: &Tuner) {
        self.center = old.center;
        self.has_center = old.has_center;
        self.note = old.note;
        self.has_note = old.has_note;
        self.applied = old.applied;
        self.detected = old.detected;
        self.target = old.target;
    }

    fn nearest(&self, m: f32) -> f32 {
        let base = m.round() as i32;
        (base - 6..=base + 6)
            .filter(|n| self.allowed[n.rem_euclid(12) as usize])
            .map(|n| n as f32)
            .fold((f32::MAX, m.round()), |best, n| if (n - m).abs() < best.0 { ((n - m).abs(), n) } else { best })
            .1
    }

    fn ratio(&mut self, f0: f32, voiced: bool, dt: f32) -> f32 {
        if !self.quantize {
            return 2f32.powf(self.transpose / 12.0);
        }
        if !voiced {
            self.has_center = false;
            self.has_note = false;
            self.detected = 0.0;
            self.target = 0.0;
            self.applied += (0.0 - self.applied) * 0.5;
            return 2f32.powf((self.applied + self.transpose) / 12.0);
        }
        let m = 69.0 + 12.0 * (f0 / 440.0).log2();
        if self.has_center && (m - self.center).abs() < 1.5 {
            self.center += (m - self.center) * (1.0 - (-dt / 0.12).exp());
        } else {
            self.center = m;
            self.has_center = true;
            self.has_note = false;
        }
        let candidate = self.nearest(self.center);
        if !self.has_note || (self.center - candidate).abs() + 0.2 < (self.center - self.note).abs() {
            self.note = candidate;
            self.has_note = true;
        }
        let ideal = self.note + (m - self.center) * self.humanize;
        let wanted = (ideal - m) * self.strength;
        let alpha = if self.retune_s <= 0.0 { 1.0 } else { 1.0 - (-dt / self.retune_s).exp() };
        self.applied += (wanted - self.applied) * alpha;
        self.detected = m;
        self.target = self.note;
        2f32.powf((self.applied + self.transpose) / 12.0)
    }
}

struct Psola {
    fs: f32,
    lag: usize,
    unvoiced_half: usize,
    buf: Vec<f32>,
    ola: Vec<f32>,
    mask: usize,
    t: i64,
    center_in: f64,
    next_center: f64,
    next_start: i64,
    half_estimate: usize,
    last_hop: f32,
    was_voiced: bool,
    yin: Yin,
}

impl Psola {
    fn new(fs: f32) -> Self {
        let lag = (LAG_SECONDS * fs) as usize;
        let size = (lag * 4).next_power_of_two();
        let unvoiced_half = (UNVOICED_HALF_SECONDS * fs) as usize;
        Self {
            fs,
            lag,
            unvoiced_half,
            buf: vec![0.0; size],
            ola: vec![0.0; size],
            mask: size - 1,
            t: 0,
            center_in: 0.0,
            next_center: unvoiced_half as f64,
            next_start: 0,
            half_estimate: unvoiced_half,
            last_hop: unvoiced_half as f32,
            was_voiced: false,
            yin: Yin::new(fs),
        }
    }

    fn adopt(&mut self, old: &Psola) {
        self.buf.copy_from_slice(&old.buf);
        self.ola.copy_from_slice(&old.ola);
        self.t = old.t;
        self.center_in = old.center_in;
        self.next_center = old.next_center;
        self.next_start = old.next_start;
        self.half_estimate = old.half_estimate;
        self.last_hop = old.last_hop;
        self.was_voiced = old.was_voiced;
        self.yin.adopt(&old.yin);
    }

    #[inline]
    fn at(&self, i: i64) -> f32 {
        if i > self.t || i <= self.t - self.buf.len() as i64 || i < 0 {
            0.0
        } else {
            self.buf[i as usize & self.mask]
        }
    }

    fn align(&self, reference: f64, nominal: f64, period: f32) -> f64 {
        let reach = (period / 4.0) as i64;
        let span = (period / 2.0) as i64;
        let r = reference.round() as i64;
        let n = nominal.round() as i64;
        let mut best = (f32::MIN, 0i64);
        for d in -reach..=reach {
            let mut dot = 0.0;
            let mut energy = 1e-9;
            for j in (-span..=span).step_by(2) {
                let v = self.at(n + d + j);
                dot += self.at(r + j) * v;
                energy += v * v;
            }
            let score = dot / energy.sqrt();
            if score > best.0 {
                best = (score, d);
            }
        }
        (n + best.1) as f64
    }

    fn grain(&mut self, tuner: &mut Tuner) {
        let f0 = self.yin.f0;
        let voiced = f0 > 0.0;
        let dt = self.last_hop / self.fs;
        let ratio = tuner.ratio(f0, voiced, dt).clamp(0.5, 2.0);
        let (p_in, p_out, half) = if voiced {
            let p_in = self.fs / f0;
            let p_out = p_in / ratio;
            let limit = (self.lag as f32 - p_in * 0.25 - 8.0) * 0.5;
            (p_in, p_out, p_in.max(p_out).min(limit).max(8.0) as usize)
        } else {
            (self.unvoiced_half as f32, self.unvoiced_half as f32, self.unvoiced_half)
        };
        let center_out = self.next_center.round() as i64;
        let wanted = center_out as f64 - self.lag as f64;
        let newest = (self.t - half as i64 - 1) as f64;
        let mut center = if voiced && self.was_voiced && (wanted - self.center_in).abs() < 4.0 * p_in as f64 {
            let steps = ((wanted - self.center_in) / p_in as f64).round().clamp(0.0, 4.0);
            if steps == 0.0 {
                self.center_in
            } else {
                self.align(self.center_in, self.center_in + steps * p_in as f64, p_in)
            }
        } else {
            wanted
        };
        if center > newest {
            center = newest;
        }
        self.center_in = center;
        let ci = center.round() as i64;
        let gain = if voiced { p_out / half as f32 } else { 1.0 };
        let h = half as i64;
        for j in 0..2 * h {
            let at_out = center_out - h + j;
            if at_out < self.t {
                continue;
            }
            let w = 0.5 - 0.5 * (PI * j as f32 / h as f32).cos();
            let v = self.at(ci - h + j);
            self.ola[at_out as usize & self.mask] += v * w * gain;
        }
        self.next_center += p_out as f64;
        self.next_start = self.next_center.round() as i64 - half as i64;
        self.half_estimate = half;
        self.last_hop = p_out;
        self.was_voiced = voiced;
    }

    #[inline]
    fn process(&mut self, x: f32, tuner: &mut Tuner) -> f32 {
        self.buf[self.t as usize & self.mask] = x;
        self.yin.push(x);
        let mut guard = 0;
        while self.next_start <= self.t && guard < 4 {
            self.grain(tuner);
            guard += 1;
        }
        let slot = self.t as usize & self.mask;
        let y = self.ola[slot];
        self.ola[slot] = 0.0;
        self.t += 1;
        y
    }
}

pub struct Shifter {
    psola: Psola,
    tuner: Tuner,
}

impl Shifter {
    pub fn autotune(fs: f32, c: &AutotuneCfg) -> Self {
        Self { psola: Psola::new(fs), tuner: Tuner::autotune(c) }
    }

    pub fn pitch(fs: f32, semitones: f32) -> Self {
        Self { psola: Psola::new(fs), tuner: Tuner::transpose(semitones) }
    }

    pub fn adopt(&mut self, old: &Shifter) {
        self.psola.adopt(&old.psola);
        self.tuner.adopt(&old.tuner);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.psola.process(x, &mut self.tuner)
    }

    pub fn readout(&self) -> (f32, f32) {
        (self.tuner.detected, self.tuner.target)
    }
}
