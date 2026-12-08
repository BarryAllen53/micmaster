use super::filters::Biquad;

const DETECT_RATE: f32 = 12000.0;
const FINE_DETECT_RATE: f32 = 24000.0;
const FINE_FROM_HZ: f32 = 150.0;
const WINDOW_SECONDS: f32 = 0.02;
const THRESHOLD: f32 = 0.15;
const FALLBACK_THRESHOLD: f32 = 0.3;
const GATE_RMS: f32 = 0.004;
const HOP_SECONDS: f32 = 0.008;
const MISSES_TO_UNVOICE: u32 = 3;
const CONTINUITY_SPAN: f32 = 0.05;
const CONTINUITY_LIMIT: f32 = 0.2;
const CONTINUITY_MARGIN: f32 = 0.08;
const HISTORY: usize = 1024;
const FULL_HISTORY: usize = 8192;

pub struct Yin {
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
    pub f0: f32,
}

impl Yin {
    pub fn new(fs: f32, min_hz: f32, max_hz: f32) -> Self {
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

    pub fn adopt(&mut self, old: &Yin) {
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
    pub fn push(&mut self, x: f32) {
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
