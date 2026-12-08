use crate::config::AutotuneCfg;
use crate::dsp::pitch::Yin;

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
    "Custom (the notes you allow)",
    "Rast (Turkish makam)",
    "Ussak and Huseyni (Turkish makam)",
    "Hicaz (Turkish makam)",
    "Hicazkar (Turkish makam)",
    "Buselik (Turkish makam, like natural minor)",
    "Kurdi (Turkish makam)",
    "Cargah (Turkish makam, like major)",
    "Quarter tones (24 per octave)",
    "Commas (53 per octave, almost free)",
];

const MAKAMS: [&[u8]; 7] = [
    &[9, 8, 5, 9, 9, 8, 5],
    &[8, 5, 9, 9, 4, 9, 9],
    &[5, 12, 5, 9, 4, 9, 9],
    &[4, 14, 4, 9, 4, 14, 4],
    &[9, 4, 9, 9, 4, 9, 9],
    &[4, 9, 9, 9, 4, 9, 9],
    &[9, 9, 4, 9, 9, 9, 4],
];
const COMMAS: f32 = 53.0;
const MAX_GRID: usize = 54;
const FIRST_MAKAM: usize = 11;
const QUARTER_TONES: usize = 18;
const ALL_COMMAS: usize = 19;

pub const CUSTOM_SCALE: usize = 10;
pub const VOICE_RANGES: [(f32, f32); 4] = [(70.0, 900.0), (65.0, 400.0), (90.0, 750.0), (160.0, 1100.0)];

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

const LAG_PERIODS: f32 = 2.5;
const LAG_EXTRA_SECONDS: f32 = 0.0015;
const UNVOICED_HALF_SECONDS: f32 = 0.006;
const MAX_DOWN_SPREAD: f32 = 1.2;
const MAX_TAPS: usize = 768;
const MAX_REACH: usize = 1536;
const TRACE: usize = 24;
const TRACE_STEP: f32 = 0.008;
const GLIDE_FROM: f32 = 2.0;
const GLIDE_TO: f32 = 6.0;

pub struct Tuner {
    quantize: bool,
    grid: [f32; MAX_GRID],
    grid_len: usize,
    tonic: f32,
    hysteresis: f32,
    reference: f32,
    strength: f32,
    retune_s: f32,
    humanize: f32,
    tolerance: f32,
    glide_keep: f32,
    transpose: f32,
    vibrato_rate: f32,
    vibrato_depth: f32,
    vibrato_phase: f32,
    held: f32,
    center: f32,
    has_center: bool,
    note: f32,
    has_note: bool,
    applied: f32,
    trace: [f32; TRACE],
    trace_len: usize,
    trace_clock: f32,
    pub detected: f32,
    pub target: f32,
}

fn fill_grid(c: &AutotuneCfg, grid: &mut [f32; MAX_GRID]) -> (usize, f32) {
    let scale = c.scale as usize;
    let mut v: Vec<f32> = Vec::with_capacity(MAX_GRID);
    let mut tonic = c.key as f32 % 12.0;
    if scale == CUSTOM_SCALE {
        tonic = 0.0;
        for i in 0..12 {
            if c.custom_notes >> i & 1 == 1 {
                v.push(i as f32 * 100.0);
            }
        }
    } else if scale == QUARTER_TONES {
        (0..24).for_each(|i| v.push(i as f32 * 50.0));
    } else if scale == ALL_COMMAS {
        (0..53).for_each(|i| v.push(i as f32 * 1200.0 / COMMAS));
    } else if scale >= FIRST_MAKAM && scale < FIRST_MAKAM + MAKAMS.len() {
        let mut commas = 0u32;
        for step in MAKAMS[scale - FIRST_MAKAM] {
            v.push(commas as f32 * 1200.0 / COMMAS);
            commas += *step as u32;
        }
    } else {
        for step in SCALE_STEPS[scale.min(SCALE_STEPS.len() - 1)] {
            v.push(*step as f32 * 100.0);
        }
    }
    if v.is_empty() {
        (0..12).for_each(|i| v.push(i as f32 * 100.0));
    }
    v.truncate(MAX_GRID);
    grid[..v.len()].copy_from_slice(&v);
    (v.len(), tonic + c.tonic_cents.clamp(-50.0, 50.0) * 0.01)
}

fn smooth(x: f32, lo: f32, hi: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Tuner {
    pub fn autotune(c: &AutotuneCfg) -> Self {
        let mut grid = [0.0; MAX_GRID];
        let (grid_len, tonic) = fill_grid(c, &mut grid);
        let mut gap = 1200.0f32;
        for i in 0..grid_len {
            let next = if i + 1 < grid_len { grid[i + 1] } else { grid[0] + 1200.0 };
            gap = gap.min(next - grid[i]);
        }
        Self {
            quantize: true,
            grid,
            grid_len,
            tonic,
            hysteresis: (gap * 0.0035).min(0.2),
            reference: c.reference_hz.clamp(400.0, 480.0),
            strength: c.strength.clamp(0.0, 1.0),
            retune_s: c.retune_ms.max(0.0) * 0.001,
            humanize: c.humanize.clamp(0.0, 1.0),
            tolerance: c.tolerance_cents.clamp(0.0, 100.0) * 0.01,
            glide_keep: c.glide_keep.clamp(0.0, 1.0),
            transpose: c.transpose,
            vibrato_rate: c.vibrato_rate_hz.clamp(0.5, 10.0),
            vibrato_depth: c.vibrato_cents.clamp(0.0, 100.0) * 0.01,
            vibrato_phase: 0.0,
            held: 0.0,
            center: 0.0,
            has_center: false,
            note: 0.0,
            has_note: false,
            applied: 0.0,
            trace: [0.0; TRACE],
            trace_len: 0,
            trace_clock: 0.0,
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
        self.vibrato_phase = old.vibrato_phase;
        self.held = old.held;
        self.trace = old.trace;
        self.trace_len = old.trace_len;
        self.trace_clock = old.trace_clock;
    }

    pub(super) fn nearest(&self, m: f32) -> f32 {
        let rel = m - self.tonic;
        let octave = (rel / 12.0).floor();
        let pos = (rel - octave * 12.0) * 100.0;
        let grid = &self.grid[..self.grid_len];
        let mut best = (f32::MAX, 0.0);
        for g in grid.iter().copied().chain([grid[0] + 1200.0, grid[self.grid_len - 1] - 1200.0]) {
            if (pos - g).abs() < best.0 {
                best = ((pos - g).abs(), g);
            }
        }
        self.tonic + octave * 12.0 + best.1 * 0.01
    }

    fn motion(&mut self, m: f32, dt: f32) -> f32 {
        self.trace_clock += dt;
        if self.trace_clock >= TRACE_STEP {
            self.trace_clock -= TRACE_STEP;
            if self.trace_len == TRACE {
                self.trace.copy_within(1.., 0);
                self.trace_len -= 1;
            }
            self.trace[self.trace_len] = m;
            self.trace_len += 1;
        }
        if self.trace_len < TRACE / 2 {
            return 0.0;
        }
        let n = self.trace_len as f32;
        let mean_i = (n - 1.0) * 0.5;
        let mean_m = self.trace[..self.trace_len].iter().sum::<f32>() / n;
        let (mut num, mut den) = (0.0, 0.0);
        for (i, v) in self.trace[..self.trace_len].iter().enumerate() {
            num += (i as f32 - mean_i) * (v - mean_m);
            den += (i as f32 - mean_i) * (i as f32 - mean_i);
        }
        (num / den / TRACE_STEP).abs()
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
            self.held = 0.0;
            self.trace_len = 0;
            self.applied += (0.0 - self.applied) * 0.5;
            return 2f32.powf((self.applied + self.transpose) / 12.0);
        }
        let m = 69.0 + 12.0 * (f0 / self.reference).log2();
        let sliding = smooth(self.motion(m, dt), GLIDE_FROM, GLIDE_TO) * self.glide_keep;
        if sliding > 0.5 || !self.has_center || (m - self.center).abs() >= 1.5 {
            self.center = m;
            self.has_center = true;
            self.has_note = false;
        } else {
            self.center += (m - self.center) * (1.0 - (-dt / 0.12).exp());
        }
        let candidate = self.nearest(self.center);
        if !self.has_note || (self.center - candidate).abs() + self.hysteresis < (self.center - self.note).abs() {
            if !self.has_note || candidate != self.note {
                self.held = 0.0;
            }
            self.note = candidate;
            self.has_note = true;
        }
        self.held += dt;
        let mut ideal = self.note + (m - self.center) * self.humanize;
        if self.vibrato_depth > 0.0 {
            self.vibrato_phase = (self.vibrato_phase + dt * self.vibrato_rate).fract();
            let onset = ((self.held - 0.2) / 0.5).clamp(0.0, 1.0);
            ideal += self.vibrato_depth * onset * (std::f32::consts::TAU * self.vibrato_phase).sin();
        }
        let miss = ideal - m;
        let eased = if self.tolerance > 0.0 && miss.abs() < self.tolerance {
            let k = miss.abs() / self.tolerance;
            miss * k * k
        } else {
            miss
        };
        let wanted = eased * self.strength * (1.0 - sliding);
        let speed = if self.retune_s <= 0.0 { 1.0 } else { 1.0 - (-dt / self.retune_s).exp() };
        let alpha = speed.max(sliding * 0.5);
        self.applied += (wanted - self.applied) * alpha;
        self.detected = m;
        self.target = self.note;
        2f32.powf((self.applied + self.transpose) / 12.0)
    }
}

struct Psola {
    fs: f32,
    lag: usize,
    formant: f32,
    unvoiced_half: usize,
    buf: Vec<f32>,
    ola: Vec<f32>,
    mask: usize,
    t: i64,
    center_in: f64,
    next_center: f64,
    next_start: i64,
    last_hop: f32,
    was_voiced: bool,
    yin: Yin,
}

impl Psola {
    fn new(fs: f32, range: (f32, f32), formant_semitones: f32) -> Self {
        let formant = 2f32.powf(formant_semitones.clamp(-6.0, 6.0) / 12.0);
        let lag = ((LAG_PERIODS * formant.max(1.0) / range.0 + LAG_EXTRA_SECONDS) * fs) as usize;
        let size = (lag * 4).next_power_of_two();
        let unvoiced_half = (UNVOICED_HALF_SECONDS * fs) as usize;
        Self {
            fs,
            lag,
            formant,
            unvoiced_half,
            buf: vec![0.0; size],
            ola: vec![0.0; size],
            mask: size - 1,
            t: 0,
            center_in: 0.0,
            next_center: unvoiced_half as f64,
            next_start: 0,
            last_hop: unvoiced_half as f32,
            was_voiced: false,
            yin: Yin::new(fs, range.0, range.1),
        }
    }

    fn adopt(&mut self, old: &Psola) {
        self.buf.copy_from_slice(&old.buf);
        self.ola.copy_from_slice(&old.ola);
        self.t = old.t;
        self.center_in = old.center_in;
        self.next_center = old.next_center;
        self.next_start = old.next_start;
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

    #[inline]
    fn sample_at(&self, position: f64) -> f32 {
        let i = position.floor();
        let f = (position - i) as f32;
        let a = self.at(i as i64);
        a + (self.at(i as i64 + 1) - a) * f
    }

    fn align(&self, reference: f64, nominal: f64, period: f32) -> f64 {
        let reach = ((period / 4.0) as i64).min(MAX_REACH as i64 / 2 - 1);
        let span = ((period / 2.0) as i64).min(MAX_TAPS as i64 - 1);
        let base = nominal.round() as i64;
        let mut taps = [0f32; MAX_TAPS];
        let count = ((2 * span) / 2 + 1) as usize;
        for (k, tap) in taps.iter_mut().take(count).enumerate() {
            *tap = self.sample_at(reference + (-span + 2 * k as i64) as f64);
        }
        let mut scores = [f32::MIN; MAX_REACH];
        let mut best = 0usize;
        for (idx, d) in (-reach..=reach).enumerate() {
            let mut dot = 0.0;
            let mut energy = 1e-9;
            for (k, tap) in taps.iter().take(count).enumerate() {
                let v = self.at(base + d - span + 2 * k as i64);
                dot += tap * v;
                energy += v * v;
            }
            scores[idx] = dot / energy.sqrt();
            if scores[idx] > scores[best] {
                best = idx;
            }
        }
        let mut offset = 0.0;
        if best > 0 && best + 1 < (2 * reach + 1) as usize {
            let (a, b, c) = (scores[best - 1], scores[best], scores[best + 1]);
            let denom = a - 2.0 * b + c;
            if denom.abs() > 1e-12 {
                offset = (0.5 * (a - c) / denom).clamp(-0.5, 0.5) as f64;
            }
        }
        base as f64 + (best as i64 - reach) as f64 + offset
    }

    fn grain(&mut self, tuner: &mut Tuner) {
        let f0 = self.yin.f0;
        let voiced = f0 > 0.0;
        let dt = self.last_hop / self.fs;
        let ratio = tuner.ratio(f0, voiced, dt).clamp(0.5, 2.0);
        let (p_in, p_out, half) = if voiced {
            let p_in = self.fs / f0;
            let p_out = p_in / ratio;
            let limit = (self.lag as f32 - p_in * 0.25 - 8.0) * 0.5 / self.formant.max(1.0);
            (p_in, p_out, p_in.max(p_out.min(p_in * MAX_DOWN_SPREAD)).min(limit).max(8.0))
        } else {
            (self.unvoiced_half as f32, self.unvoiced_half as f32, self.unvoiced_half as f32)
        };
        let center_out = self.next_center;
        let wanted = center_out - self.lag as f64;
        let spread = if voiced { self.formant as f64 } else { 1.0 };
        let newest = (self.t as f64) - half as f64 * spread - 3.0;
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
        let gain = if voiced { p_out / half } else { 1.0 };
        let reach = half as f64;
        let first = (center_out - reach).ceil() as i64;
        let last = (center_out + reach).floor() as i64;
        for at_out in first.max(self.t)..=last {
            let rel = at_out as f64 - center_out;
            let w = 0.5 + 0.5 * (std::f64::consts::PI * rel / reach).cos() as f32;
            let v = self.sample_at(center + rel * spread);
            self.ola[at_out as usize & self.mask] += v * w * gain;
        }
        self.next_center += p_out as f64;
        self.next_start = (self.next_center - half as f64).round() as i64;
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
        let range = VOICE_RANGES[(c.voice as usize).min(VOICE_RANGES.len() - 1)];
        Self { psola: Psola::new(fs, range, c.formant), tuner: Tuner::autotune(c) }
    }

    pub fn voice(fs: f32, semitones: f32, formant: f32) -> Self {
        Self { psola: Psola::new(fs, VOICE_RANGES[0], formant), tuner: Tuner::transpose(semitones) }
    }

    pub fn adopt(&mut self, old: &Shifter) {
        if self.latency() != old.latency() {
            return;
        }
        self.psola.adopt(&old.psola);
        self.tuner.adopt(&old.tuner);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.psola.process(x, &mut self.tuner)
    }

    pub fn latency(&self) -> usize {
        self.psola.lag
    }

    pub fn readout(&self) -> (f32, f32) {
        (self.tuner.detected, self.tuner.target)
    }
}
