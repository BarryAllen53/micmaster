use crate::dsp::fft::RealFft;
use crate::dsp::filters::Biquad;

const DETECT_RATE: f32 = 16000.0;
const PERIODS_IN_WINDOW: f32 = 2.0;
const KEY_MAXIMUM_SHARE: f32 = 0.9;
const VOICE_ON_CLARITY: f32 = 0.8;
const VOICE_KEEP_CLARITY: f32 = 0.6;
const GATE_RMS: f32 = 0.003;
const MISSES_TO_UNVOICE: u32 = 3;
const OCTAVE_KEEP: f32 = 0.8;
const OCTAVE_SPAN: f32 = 0.06;
const TRACK_FRAMES: usize = 1024;
const OCTAVE_RATIO_SPAN: f32 = 0.15;
const MAX_GUARDED_FRAMES: u32 = 25;

#[derive(Clone, Copy, Default)]
pub struct Frame {
    pub f0: f32,
    pub clarity: f32,
}

pub struct Track {
    frames: Vec<Frame>,
    count: u64,
    hop: f64,
    offset: f64,
}

impl Track {
    fn new(hop: usize, center_delay: f64) -> Self {
        Self { frames: vec![Frame::default(); TRACK_FRAMES], count: 0, hop: hop as f64, offset: hop as f64 - center_delay }
    }

    fn push(&mut self, f: Frame) {
        self.frames[(self.count % TRACK_FRAMES as u64) as usize] = f;
        self.count += 1;
    }

    pub fn hop(&self) -> f64 {
        self.hop
    }

    pub fn len(&self) -> u64 {
        self.count
    }

    pub fn time_of(&self, i: u64) -> f64 {
        self.offset + i as f64 * self.hop
    }

    pub fn head_time(&self) -> f64 {
        if self.count == 0 {
            f64::MIN
        } else {
            self.time_of(self.count - 1)
        }
    }

    pub fn get(&self, i: u64) -> Frame {
        if i >= self.count || self.count - i > TRACK_FRAMES as u64 {
            Frame::default()
        } else {
            self.frames[(i % TRACK_FRAMES as u64) as usize]
        }
    }

    pub fn f0_at(&self, time: f64) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        let x = (time - self.offset) / self.hop;
        if x < 0.0 {
            return 0.0;
        }
        let i = x.floor() as u64;
        if i + 1 >= self.count {
            return self.get(self.count - 1).f0;
        }
        let fr = (x - i as f64) as f32;
        let (a, b) = (self.get(i).f0, self.get(i + 1).f0);
        if a > 0.0 && b > 0.0 {
            a * (b / a).powf(fr)
        } else if fr < 0.5 {
            a
        } else {
            b
        }
    }

    pub fn voiced_at(&self, time: f64) -> bool {
        if self.count == 0 {
            return false;
        }
        let x = (time - self.offset) / self.hop;
        if x < 0.0 {
            return false;
        }
        let i = x.floor() as u64;
        if i + 1 >= self.count {
            return self.get(self.count - 1).f0 > 0.0;
        }
        let (a, b) = (self.get(i).f0, self.get(i + 1).f0);
        if (a > 0.0) == (b > 0.0) || x - (i as f64) < 0.5 {
            a > 0.0
        } else {
            b > 0.0
        }
    }
}

pub struct Detector {
    decim: usize,
    fd: f32,
    lp: [Biquad; 2],
    phase: usize,
    hist: Vec<f32>,
    pos: usize,
    window: usize,
    tau_min: usize,
    tau_max: usize,
    fft: RealFft,
    frame: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    samples: Vec<f32>,
    nsdf: Vec<f32>,
    hop: usize,
    since: usize,
    recent: [f32; 3],
    misses: u32,
    guarded: u32,
    f0: f32,
    pub track: Track,
}

impl Detector {
    pub fn new(fs: f32, min_hz: f32, max_hz: f32, hop_seconds: f32) -> Self {
        let decim = ((fs / DETECT_RATE).round() as usize).max(1);
        let fd = fs / decim as f32;
        let tau_max = (fd / min_hz).ceil() as usize + 1;
        let tau_min = ((fd / max_hz).floor() as usize).max(2);
        let window = ((PERIODS_IN_WINDOW * fd / min_hz).ceil() as usize).max(tau_max + 2);
        let n = (2 * window).next_power_of_two();
        let hop = ((hop_seconds * fs) as usize).max(1);
        let cutoff = 0.4 * fd;
        Self {
            decim,
            fd,
            lp: [Biquad::lowpass(fs, cutoff, 0.541), Biquad::lowpass(fs, cutoff, 1.307)],
            phase: 0,
            hist: vec![0.0; window.next_power_of_two()],
            pos: 0,
            window,
            tau_min,
            tau_max,
            fft: RealFft::new(n),
            frame: vec![0.0; n],
            re: vec![0.0; n / 2 + 1],
            im: vec![0.0; n / 2 + 1],
            samples: vec![0.0; window],
            nsdf: vec![0.0; tau_max + 2],
            hop,
            since: 0,
            recent: [0.0; 3],
            misses: 0,
            guarded: 0,
            f0: 0.0,
            track: Track::new(hop, (window * decim) as f64 * 0.5),
        }
    }

    pub fn adopt(&mut self, old: &Detector) {
        if self.window != old.window || self.decim != old.decim {
            return;
        }
        self.lp = old.lp;
        self.phase = old.phase;
        self.hist.copy_from_slice(&old.hist);
        self.pos = old.pos;
        self.since = old.since;
        self.recent = old.recent;
        self.misses = old.misses;
        self.guarded = old.guarded;
        self.f0 = old.f0;
        self.track.frames.copy_from_slice(&old.track.frames);
        self.track.count = old.track.count;
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        let first = self.lp[0].process(x);
        let y = self.lp[1].process(first);
        self.phase += 1;
        if self.phase == self.decim {
            self.phase = 0;
            let mask = self.hist.len() - 1;
            self.hist[self.pos & mask] = y;
            self.pos = self.pos.wrapping_add(1);
        }
        self.since += 1;
        if self.since >= self.hop {
            self.since = 0;
            let frame = self.update();
            self.track.push(frame);
        }
    }

    fn update(&mut self) -> Frame {
        let (estimate, clarity) = self.estimate().unwrap_or((0.0, 0.0));
        let needed = if self.f0 > 0.0 { VOICE_KEEP_CLARITY } else { VOICE_ON_CLARITY };
        if estimate > 0.0 && clarity >= needed {
            self.misses = 0;
            self.recent = [self.recent[1], self.recent[2], estimate];
            let mut sorted = self.recent;
            sorted.sort_by(|a, b| a.total_cmp(b));
            self.f0 = if self.recent[0] > 0.0 { sorted[1] } else { estimate };
        } else {
            self.misses += 1;
            if self.misses >= MISSES_TO_UNVOICE {
                self.f0 = 0.0;
                self.recent = [0.0; 3];
            }
        }
        Frame { f0: self.f0, clarity }
    }

    fn compute_nsdf(&mut self) -> bool {
        let w = self.window;
        let mask = self.hist.len() - 1;
        let start = self.pos.wrapping_sub(w);
        let mut energy = 0.0;
        for i in 0..w {
            let v = self.hist[start.wrapping_add(i) & mask];
            self.samples[i] = v;
            energy += v * v;
        }
        if (energy / w as f32).sqrt() < GATE_RMS {
            return false;
        }
        self.frame[..w].copy_from_slice(&self.samples);
        self.frame[w..].fill(0.0);
        self.fft.forward(&self.frame, &mut self.re, &mut self.im);
        for (r, i) in self.re.iter_mut().zip(self.im.iter_mut()) {
            *r = *r * *r + *i * *i;
            *i = 0.0;
        }
        self.fft.inverse(&mut self.re, &mut self.im, &mut self.frame);
        let mut m = 2.0 * energy;
        self.nsdf[0] = 1.0;
        for tau in 1..=self.tau_max {
            m -= self.samples[tau - 1] * self.samples[tau - 1] + self.samples[w - tau] * self.samples[w - tau];
            self.nsdf[tau] = if m > 1e-12 { 2.0 * self.frame[tau] / m } else { 0.0 };
        }
        true
    }

    fn interpolate(&self, tau: usize) -> f32 {
        if tau == 0 || tau >= self.tau_max {
            return tau as f32;
        }
        let (a, b, c) = (self.nsdf[tau - 1], self.nsdf[tau], self.nsdf[tau + 1]);
        let denom = a - 2.0 * b + c;
        if denom.abs() > 1e-9 {
            tau as f32 + (0.5 * (a - c) / denom).clamp(-1.0, 1.0)
        } else {
            tau as f32
        }
    }

    fn local_peak(&self, around: f32) -> Option<usize> {
        let lo = ((around * (1.0 - OCTAVE_SPAN)).floor() as usize).max(self.tau_min).max(1);
        let hi = ((around * (1.0 + OCTAVE_SPAN)).ceil() as usize).min(self.tau_max - 1);
        (lo <= hi).then(|| (lo..=hi).fold(lo, |best, t| if self.nsdf[t] > self.nsdf[best] { t } else { best }))
    }

    fn estimate(&mut self) -> Option<(f32, f32)> {
        if !self.compute_nsdf() {
            return None;
        }
        let mut peaks: [(usize, f32); 32] = [(0, 0.0); 32];
        let mut count = 0;
        let mut tau = 1;
        while tau <= self.tau_max && self.nsdf[tau] > 0.0 {
            tau += 1;
        }
        let mut best_in_lobe: Option<(usize, f32)> = None;
        while tau < self.tau_max {
            let v = self.nsdf[tau];
            if v > 0.0 {
                if best_in_lobe.is_none_or(|(_, b)| v > b) {
                    best_in_lobe = Some((tau, v));
                }
            } else if let Some(p) = best_in_lobe.take() {
                if p.0 >= self.tau_min && count < peaks.len() {
                    peaks[count] = p;
                    count += 1;
                }
            }
            tau += 1;
        }
        if let Some(p) = best_in_lobe {
            if p.0 >= self.tau_min && p.0 < self.tau_max && count < peaks.len() {
                peaks[count] = p;
                count += 1;
            }
        }
        let top = peaks[..count].iter().fold(0.0f32, |m, p| m.max(p.1));
        if top <= 0.0 {
            return None;
        }
        let mut chosen = peaks[..count].iter().find(|p| p.1 >= KEY_MAXIMUM_SHARE * top)?.0;
        if self.f0 > 0.0 {
            let previous = self.fd / self.f0;
            if (chosen as f32 / previous - 2.0).abs() < OCTAVE_RATIO_SPAN {
                if self.guarded < MAX_GUARDED_FRAMES {
                    if let Some(t) = self.local_peak(previous) {
                        if self.nsdf[t] >= OCTAVE_KEEP * self.nsdf[chosen] {
                            chosen = t;
                            self.guarded += 1;
                        }
                    }
                }
            } else {
                self.guarded = 0;
            }
        }
        let clarity = self.nsdf[chosen];
        Some((self.fd / self.interpolate(chosen), clarity))
    }
}
