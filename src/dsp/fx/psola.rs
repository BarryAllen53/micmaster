use crate::config::AutotuneCfg;
use crate::dsp::filters::Biquad;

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

const DETECT_RATE: f32 = 12000.0;
const FINE_DETECT_RATE: f32 = 24000.0;
const FINE_FROM_HZ: f32 = 150.0;
const WINDOW_SECONDS: f32 = 0.02;
const THRESHOLD: f32 = 0.15;
const FALLBACK_THRESHOLD: f32 = 0.3;
const GATE_RMS: f32 = 0.004;
const HOP_SECONDS: f32 = 0.008;
const MISSES_TO_UNVOICE: u32 = 3;
const LAG_PERIODS: f32 = 2.5;
const LAG_EXTRA_SECONDS: f32 = 0.0015;
const CONTINUITY_SPAN: f32 = 0.05;
const CONTINUITY_LIMIT: f32 = 0.2;
const CONTINUITY_MARGIN: f32 = 0.08;
const UNVOICED_HALF_SECONDS: f32 = 0.006;
const MAX_TAPS: usize = 768;
const MAX_REACH: usize = 1536;
const TRACE: usize = 24;
const TRACE_STEP: f32 = 0.008;
const GLIDE_FROM: f32 = 2.0;
const GLIDE_TO: f32 = 6.0;
const HISTORY: usize = 1024;
const FULL_HISTORY: usize = 8192;

struct Yin {
    fs: f32,
    decim: usize,
    window: usize,
    fd: f32,
    tau_min: usize,
    tau_max: usize,
    lp: [Biquad; 2],
    phase: usize,
    hist: Vec<f32>,
    pos: usize,
    full: Vec<f32>,
    full_pos: usize,
    hop: usize,
    since: usize,
    frame: Vec<f32>,
    diff: Vec<f32>,
    recent: [f32; 3],
    misses: u32,
    f0: f32,
}

impl Yin {
    fn new(fs: f32, min_hz: f32, max_hz: f32) -> Self {
        let rate = if min_hz >= FINE_FROM_HZ { FINE_DETECT_RATE } else { DETECT_RATE };
        let decim = ((fs / rate).round() as usize).max(1);
        let fd = fs / decim as f32;
        let window = ((fd * WINDOW_SECONDS) as usize).max(128);
        let tau_min = (fd / max_hz).ceil() as usize;
        let tau_max = (fd / min_hz).floor() as usize;
        Self {
            fs,
            decim,
            window,
            fd,
            tau_min,
            tau_max,
            lp: [Biquad::lowpass(fs, 0.38 * fd, 0.707); 2],
            phase: 0,
            hist: vec![0.0; HISTORY],
            pos: 0,
            full: vec![0.0; FULL_HISTORY],
            full_pos: 0,
            hop: (HOP_SECONDS * fs) as usize,
            since: 0,
            frame: vec![0.0; window + tau_max + 1],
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
        self.full.copy_from_slice(&old.full);
        self.full_pos = old.full_pos;
        self.since = old.since;
        self.recent = old.recent;
        self.misses = old.misses;
        self.f0 = old.f0;
    }

    #[inline]
    fn push(&mut self, x: f32) {
        let first = self.lp[0].process(x);
        let y = self.lp[1].process(first);
        self.full[self.full_pos] = y;
        self.full_pos = (self.full_pos + 1) % FULL_HISTORY;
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
        let n = self.window + self.tau_max;
        for i in 0..n {
            self.frame[i] = self.hist[(self.pos + HISTORY - n + i) % HISTORY];
        }
        let energy: f32 = self.frame[self.tau_max..n].iter().map(|v| v * v).sum::<f32>() / self.window as f32;
        if energy.sqrt() < GATE_RMS {
            return None;
        }
        let tau_max = self.tau_max;
        for tau in 1..=tau_max {
            let mut s = 0.0;
            for j in 0..self.window {
                let e = self.frame[j] - self.frame[j + tau];
                s += e * e;
            }
            self.diff[tau] = s;
        }
        let mut running = 0.0;
        self.diff[0] = 1.0;
        for (tau, d) in self.diff.iter_mut().enumerate().take(tau_max + 1).skip(1) {
            running += *d;
            *d = if running > 0.0 { *d * tau as f32 / running } else { 1.0 };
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
        if self.f0 > 0.0 {
            let previous = self.fd / self.f0;
            if (found as f32 / previous - 1.0).abs() > 2.0 * CONTINUITY_SPAN {
                let lo = ((previous * (1.0 - CONTINUITY_SPAN)).floor() as usize).max(self.tau_min).max(2);
                let hi = ((previous * (1.0 + CONTINUITY_SPAN)).ceil() as usize).min(tau_max - 1);
                if lo < hi {
                    let (t, v) = (lo..=hi).map(|t| (t, cm[t])).fold((lo, f32::MAX), |a, b| if b.1 < a.1 { b } else { a });
                    if v < CONTINUITY_LIMIT && v < cm[found] + CONTINUITY_MARGIN {
                        found = t;
                    }
                }
            }
        }
        let (a, b, c) = (cm[found - 1], cm[found], cm[found + 1]);
        let denom = a - 2.0 * b + c;
        let offset = if denom.abs() > 1e-9 { (0.5 * (a - c) / denom).clamp(-1.0, 1.0) } else { 0.0 };
        let coarse = (found as f32 + offset) * self.decim as f32;
        Some(self.fs / self.refine(coarse))
    }

    fn refine(&self, coarse: f32) -> f32 {
        let center = coarse.round() as usize;
        let reach = self.decim + 1;
        let lo = center.saturating_sub(reach).max(2);
        let hi = center + reach;
        let w = (self.window * self.decim).max(2 * hi).min(FULL_HISTORY - hi - 2);
        let start = self.full_pos + FULL_HISTORY - (w + hi);
        let diff = |tau: usize| -> f32 {
            let mut s = 0.0;
            for j in 0..w {
                let e = self.full[(start + j) % FULL_HISTORY] - self.full[(start + j + tau) % FULL_HISTORY];
                s += e * e;
            }
            s
        };
        let values: Vec<f32> = (lo - 1..=hi + 1).map(diff).collect();
        let (best, _) = (1..values.len() - 1).map(|i| (i, values[i])).fold((1, f32::MAX), |a, b| if b.1 < a.1 { b } else { a });
        let (a, b, c) = (values[best - 1], values[best], values[best + 1]);
        let denom = a - 2.0 * b + c;
        let offset = if denom.abs() > 1e-12 { (0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { 0.0 };
        let refined = (lo - 1 + best) as f32 + offset;
        if (refined - coarse).abs() <= reach as f32 {
            refined
        } else {
            coarse
        }
    }
}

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
            (p_in, p_out, p_in.max(p_out).min(limit).max(8.0))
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

    pub fn pitch(fs: f32, semitones: f32) -> Self {
        Self { psola: Psola::new(fs, VOICE_RANGES[0], 0.0), tuner: Tuner::transpose(semitones) }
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
