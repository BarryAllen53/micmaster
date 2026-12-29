use super::detect::{Detector, Track};
use super::scale::{Grid, KeyFinder, AUTO_KEY, VOICE_RANGES};
use crate::config::{AutotuneCfg, NoteTuneCfg};
use std::collections::VecDeque;

const UNVOICED_STEP_SECONDS: f32 = 0.005;
const VOICING_FADE_SECONDS: f32 = 0.008;
const MAX_DOWN_SPREAD: f32 = 1.2;
const MAX_FORMANT_SEMITONES: f32 = 6.0;
const MARKS: usize = 64;
const MAX_TAPS: usize = 512;
const TAP_STEP: i64 = 4;
const SLIDE_SEGMENTS: usize = 4;
const SLIDE_SEGMENT_SECONDS: f64 = 0.04;
const SLIDE_AHEAD_SECONDS: f64 = 0.02;
const FINE_HOP_SECONDS: f32 = 0.003;
const COARSE_HOP_SECONDS: f32 = 0.006;
const GLIDE_FROM: f32 = 2.0;
const GLIDE_TO: f32 = 6.0;
const CENTER_SECONDS: f32 = 0.1;
const CENTER_ONSET_SECONDS: f32 = 0.015;
const NOTE_RESET: f32 = 0.8;
const ONSET_SECONDS: f32 = 0.06;
const SUSTAIN_FROM: f32 = 0.15;
const SUSTAIN_TO: f32 = 0.5;
const VIBRATO_ONSET: (f32, f32) = (0.2, 0.7);
const KEY_FROM_HELD: f32 = 0.1;
const SPLIT_SEMITONES: f32 = 0.75;
const NOTE_SWITCH_MARGIN: f32 = 0.15;
const SETTLED_SECONDS: f32 = 0.08;
const SPLIT_SECONDS: f32 = 0.05;
const LIVE_SPLIT_SECONDS: f32 = 0.025;
const GAP_SECONDS: f32 = 0.04;
const NOTE_ONSET_SECONDS: f32 = 0.04;
const NOTE_OUTLIER: f32 = 1.5;
const HEAD_SECONDS: f32 = 0.03;
const DRIFT_HALF_SECONDS: f64 = 0.075;
const NEIGHBOUR_GAP_SECONDS: f64 = 0.12;
const SHIFT_SMOOTH_SECONDS: f32 = 0.008;
const KEEP_NOTES_SECONDS: f64 = 2.0;
const MAX_NOTES: usize = 96;

fn smooth(x: f32, lo: f32, hi: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn pick(grid: &Grid, center: f32, current: Option<f32>) -> f32 {
    let candidate = grid.nearest(center);
    match current {
        Some(n) if grid.cost(center, candidate) + grid.hysteresis >= grid.cost(center, n) => n,
        _ => candidate,
    }
}

struct Scale {
    grid: Grid,
    finder: Option<KeyFinder>,
    tonic_cents: f32,
    reference: f32,
}

impl Scale {
    fn new(key: u8, scale: u8, tonic_cents: f32, custom_notes: u16, reference_hz: f32) -> Self {
        let auto = key == AUTO_KEY;
        let finder = auto.then(KeyFinder::new);
        let grid = match &finder {
            Some(f) => f.grid(tonic_cents),
            None => Grid::new(scale as usize, key, tonic_cents, custom_notes),
        };
        Self { grid, finder, tonic_cents, reference: reference_hz.clamp(400.0, 480.0) }
    }

    fn adopt(&mut self, old: &Scale) {
        if let (Some(a), Some(b)) = (&mut self.finder, &old.finder) {
            a.adopt(b);
            self.grid = a.grid(self.tonic_cents);
        }
    }

    fn midi(&self, f0: f32) -> f32 {
        69.0 + 12.0 * (f0 / self.reference).log2()
    }

    fn observe(&mut self, m: f32, dt: f32) {
        if let Some(f) = &mut self.finder {
            if f.observe(m, dt) {
                self.grid = f.grid(self.tonic_cents);
            }
        }
    }

    fn key_code(&self) -> f32 {
        self.finder.as_ref().map_or(-1.0, |f| f.code())
    }
}

struct AutoTune {
    scale: Scale,
    strength: f32,
    retune_s: f32,
    humanize: f32,
    flex: f32,
    natural_vibrato: f32,
    glide_keep: f32,
    vibrato_depth: f32,
    vibrato_rate: f32,
    vibrato_phase: f32,
    center: Option<f32>,
    head: Option<f32>,
    depart: f32,
    note: Option<f32>,
    held: f32,
    note_sum: f32,
    note_weight: f32,
    applied: f32,
    detected: f32,
    target: f32,
}

impl AutoTune {
    fn new(c: &AutotuneCfg) -> Self {
        Self {
            scale: Scale::new(c.key, c.scale, c.tonic_cents, c.custom_notes, c.reference_hz),
            strength: c.strength.clamp(0.0, 1.0),
            retune_s: c.retune_ms.max(0.0) * 0.001,
            humanize: c.humanize.clamp(0.0, 1.0),
            flex: c.flex_tune_cents.clamp(0.0, 300.0) * 0.01,
            natural_vibrato: c.natural_vibrato.clamp(0.0, 2.0),
            glide_keep: c.glide_keep.clamp(0.0, 1.0),
            vibrato_depth: c.vibrato_cents.clamp(0.0, 100.0) * 0.01,
            vibrato_rate: c.vibrato_rate_hz.clamp(0.5, 10.0),
            vibrato_phase: 0.0,
            center: None,
            head: None,
            depart: 0.0,
            note: None,
            held: 0.0,
            note_sum: 0.0,
            note_weight: 0.0,
            applied: 0.0,
            detected: 0.0,
            target: 0.0,
        }
    }

    fn adopt(&mut self, old: &AutoTune) {
        self.scale.adopt(&old.scale);
        self.vibrato_phase = old.vibrato_phase;
        self.center = old.center;
        self.head = old.head;
        self.depart = old.depart;
        self.note = old.note;
        self.held = old.held;
        self.note_sum = old.note_sum;
        self.note_weight = old.note_weight;
        self.applied = old.applied;
        self.detected = old.detected;
        self.target = old.target;
    }

    fn unvoiced(&mut self) {
        self.center = None;
        self.head = None;
        self.depart = 0.0;
        self.note = None;
        self.held = 0.0;
        self.note_sum = 0.0;
        self.note_weight = 0.0;
        self.applied *= 0.5;
        self.detected = 0.0;
        self.target = 0.0;
    }

    fn shift(&mut self, m: f32, slope: f32, dt: f32) -> f32 {
        let sliding = smooth(slope.abs(), GLIDE_FROM, GLIDE_TO) * self.glide_keep;
        let head = self.head.map_or(m, |h| h + (m - h) * (1.0 - (-dt / HEAD_SECONDS).exp()));
        self.head = Some(head);
        let near = self.scale.grid.nearest(head);
        self.depart = match self.note {
            Some(n) if (near - n).abs() > 0.01 && (head - n).abs() - (head - near).abs() > NOTE_SWITCH_MARGIN => self.depart + dt,
            _ => 0.0,
        };
        let center = match self.center {
            Some(c) if sliding <= 0.5 && (m - c).abs() < NOTE_RESET && self.depart < LIVE_SPLIT_SECONDS => {
                let tau = CENTER_ONSET_SECONDS + (CENTER_SECONDS - CENTER_ONSET_SECONDS) * smooth(self.held, ONSET_SECONDS, SUSTAIN_TO);
                c + (m - c) * (1.0 - (-dt / tau).exp())
            }
            _ => {
                self.note = None;
                self.depart = 0.0;
                head
            }
        };
        self.center = Some(center);
        let note = pick(&self.scale.grid, center, self.note);
        if self.note != Some(note) {
            self.held = 0.0;
            self.note_sum = 0.0;
            self.note_weight = 0.0;
        }
        self.note = Some(note);
        self.held += dt;
        if self.held > ONSET_SECONDS {
            self.note_sum += center * dt;
            self.note_weight += dt;
        }
        if self.held > KEY_FROM_HELD {
            self.scale.observe(center, dt);
        }
        let mean = if self.note_weight > 0.0 { self.note_sum / self.note_weight } else { center };
        let h = self.humanize * smooth(self.held, SUSTAIN_FROM, SUSTAIN_TO);
        let base = center + (mean - center) * h;
        let flex = if self.flex > 0.0 { 1.0 - smooth((note - center).abs(), 0.5 * self.flex, self.flex) } else { 1.0 };
        let wanted = (note - base) * self.strength * flex * (1.0 - sliding);
        let speed = if self.retune_s <= 0.0 { 1.0 } else { 1.0 - (-dt * 3.0 / self.retune_s).exp() };
        self.applied += (wanted - self.applied) * speed.max(sliding * 0.5);
        let vibrato = (m - center) * (self.natural_vibrato - 1.0) * (1.0 - sliding);
        let mut added = 0.0;
        if self.vibrato_depth > 0.0 {
            self.vibrato_phase = (self.vibrato_phase + dt * self.vibrato_rate).fract();
            added = self.vibrato_depth * smooth(self.held, VIBRATO_ONSET.0, VIBRATO_ONSET.1) * (std::f32::consts::TAU * self.vibrato_phase).sin();
        }
        self.detected = m;
        self.target = note;
        self.applied + vibrato + added
    }
}

#[derive(Clone, Copy)]
struct Note {
    start: f64,
    end: f64,
    open: bool,
    sum: f32,
    weight: f32,
    mean: f32,
    target: f32,
}

struct NoteTune {
    scale: Scale,
    center_amount: f32,
    drift_amount: f32,
    vibrato_gain: f32,
    transition: f64,
    notes: VecDeque<Note>,
    next_frame: u64,
    head: Option<f32>,
    depart_frames: u32,
    depart_start: f64,
    unvoiced_frames: u32,
    last_voiced: f64,
    applied: f32,
    detected: f32,
    target: f32,
}

impl NoteTune {
    fn new(c: &NoteTuneCfg, fs: f32) -> Self {
        Self {
            scale: Scale::new(c.key, c.scale, c.tonic_cents, c.custom_notes, c.reference_hz),
            center_amount: c.pitch_center.clamp(0.0, 1.0),
            drift_amount: c.pitch_drift.clamp(0.0, 1.0),
            vibrato_gain: c.vibrato.clamp(0.0, 2.0),
            transition: (c.transition_ms.clamp(0.0, 300.0) * 0.001 * fs) as f64,
            notes: VecDeque::with_capacity(MAX_NOTES),
            next_frame: 0,
            head: None,
            depart_frames: 0,
            depart_start: 0.0,
            unvoiced_frames: 0,
            last_voiced: 0.0,
            applied: 0.0,
            detected: 0.0,
            target: 0.0,
        }
    }

    fn adopt(&mut self, old: &NoteTune) {
        self.scale.adopt(&old.scale);
        self.notes.clone_from(&old.notes);
        self.next_frame = old.next_frame;
        self.head = old.head;
        self.depart_frames = old.depart_frames;
        self.depart_start = old.depart_start;
        self.unvoiced_frames = old.unvoiced_frames;
        self.last_voiced = old.last_voiced;
        self.applied = old.applied;
        self.detected = old.detected;
        self.target = old.target;
        for n in self.notes.iter_mut() {
            n.target = pick(&self.scale.grid, n.mean, Some(n.target));
        }
    }

    fn open(&mut self, start: f64, m: f32) {
        if self.notes.len() == MAX_NOTES {
            self.notes.pop_front();
        }
        let target = pick(&self.scale.grid, m, None);
        self.notes.push_back(Note { start, end: start, open: true, sum: 0.0, weight: 0.0, mean: m, target });
    }

    fn ingest(&mut self, track: &Track, fs: f32) {
        let hop_s = (track.hop() / fs as f64) as f32;
        while self.next_frame < track.len() {
            let i = self.next_frame;
            self.next_frame += 1;
            let frame = track.get(i);
            let time = track.time_of(i);
            if frame.f0 <= 0.0 {
                self.unvoiced_frames += 1;
                if self.unvoiced_frames as f32 * hop_s >= GAP_SECONDS {
                    if let Some(n) = self.notes.back_mut().filter(|n| n.open) {
                        n.open = false;
                        n.end = self.last_voiced;
                    }
                    self.head = None;
                    self.depart_frames = 0;
                }
                continue;
            }
            self.unvoiced_frames = 0;
            self.last_voiced = time;
            let m = self.scale.midi(frame.f0);
            let head = match self.head {
                Some(h) => h + (m - h) * (1.0 - (-hop_s / HEAD_SECONDS).exp()),
                None => m,
            };
            self.head = Some(head);
            let Some(n) = self.notes.back().copied().filter(|n| n.open) else {
                self.open(time, m);
                continue;
            };
            let near = self.scale.grid.nearest(head);
            let closer = (near - n.target).abs() > 0.01 && (head - n.target).abs() - (head - near).abs() > NOTE_SWITCH_MARGIN;
            if (head - n.mean).abs() > SPLIT_SEMITONES || closer {
                if self.depart_frames == 0 {
                    self.depart_start = time;
                }
                self.depart_frames += 1;
                if self.depart_frames as f32 * hop_s >= SPLIT_SECONDS {
                    if let Some(last) = self.notes.back_mut() {
                        last.open = false;
                        last.end = self.depart_start;
                    }
                    self.depart_frames = 0;
                    self.open(self.depart_start, head);
                    continue;
                }
            } else {
                self.depart_frames = 0;
            }
            let grid = self.scale.grid;
            let Some(n) = self.notes.back_mut() else { continue };
            n.end = time;
            let age = ((time - n.start) / fs as f64) as f32;
            if age > NOTE_ONSET_SECONDS && (m - n.mean).abs() < NOTE_OUTLIER {
                let w = frame.clarity.max(0.1) * hop_s;
                n.sum += m * w;
                n.weight += w;
                n.mean = n.sum / n.weight;
            } else if n.weight <= 0.0 {
                n.mean = head;
            }
            n.target = pick(&grid, n.mean, (n.weight >= SETTLED_SECONDS).then_some(n.target));
            let mean = n.mean;
            if n.weight > 0.0 {
                self.scale.observe(mean, hop_s);
            }
        }
    }

    fn note_shift(&self, n: &Note) -> f32 {
        (n.target - n.mean) * self.center_amount
    }

    fn local_center(track: &Track, scale: &Scale, time: f64, half: f64, from: f64, to: f64) -> Option<f32> {
        let hop = track.hop();
        let lo = (time - half).max(from);
        let hi = (time + half).min(to);
        let mut at = lo;
        let (mut sum, mut count) = (0.0, 0);
        while at <= hi {
            let f = track.f0_at(at);
            if f > 0.0 {
                sum += scale.midi(f);
                count += 1;
            }
            at += hop;
        }
        (count > 0).then_some(sum / count as f32)
    }

    fn shift(&mut self, time: f64, f0: f32, track: &Track, fs: f32, dt: f32) -> f32 {
        self.ingest(track, fs);
        let keep = time - KEEP_NOTES_SECONDS * fs as f64;
        while self.notes.len() > 2 && self.notes.front().is_some_and(|n| n.end < keep) {
            self.notes.pop_front();
        }
        let Some(idx) = self.notes.iter().position(|n| time >= n.start && time <= n.end + track.hop()) else {
            return self.applied;
        };
        let n = self.notes[idx];
        let gap = NEIGHBOUR_GAP_SECONDS * fs as f64;
        let mut wanted = self.note_shift(&n);
        let half = 0.5 * self.transition;
        if half > 0.0 {
            if let Some(p) = idx.checked_sub(1).map(|i| self.notes[i]).filter(|p| n.start - p.end < gap) {
                let into = time - n.start;
                if into < half {
                    let w = (0.5 + 0.5 * into / half) as f32;
                    wanted = self.note_shift(&p) + (wanted - self.note_shift(&p)) * w;
                }
            }
            if let Some(q) = self.notes.get(idx + 1).copied().filter(|q| q.start - n.end < gap) {
                let left = n.end - time;
                if left < half {
                    let w = (0.5 - 0.5 * left / half) as f32;
                    wanted += (self.note_shift(&q) - wanted) * w;
                }
            }
        }
        let m = self.scale.midi(f0);
        let center = Self::local_center(track, &self.scale, time, DRIFT_HALF_SECONDS * fs as f64, n.start, n.end).unwrap_or(m);
        wanted += -(center - n.mean) * self.drift_amount + (m - center) * (self.vibrato_gain - 1.0);
        self.applied += (wanted - self.applied) * (1.0 - (-dt / SHIFT_SMOOTH_SECONDS).exp());
        self.detected = n.mean;
        self.target = n.target;
        self.applied
    }
}

enum Control {
    Transpose,
    Auto(Box<AutoTune>),
    Note(Box<NoteTune>),
}

impl Control {
    fn adopt(&mut self, old: &Control) {
        match (self, old) {
            (Control::Auto(a), Control::Auto(b)) => a.adopt(b),
            (Control::Note(a), Control::Note(b)) => a.adopt(b),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Mark {
    at: f64,
    period: f32,
    voiced: bool,
}

pub struct Shifter {
    fs: f32,
    detector: Detector,
    control: Control,
    transpose: f32,
    formant: f32,
    lag: usize,
    max_half: f32,
    unvoiced_step: f64,
    fade_step: f32,
    buf: Vec<f32>,
    ola: Vec<f32>,
    weight: Vec<f32>,
    mask: usize,
    t: i64,
    marks: [Mark; MARKS],
    mark_count: usize,
    next_syn: f64,
    last_syn: f64,
    voicing: f32,
}

impl Shifter {
    fn build(fs: f32, range: (f32, f32), formant_semitones: f32, transpose: f32, lookahead_s: f32, control: Control) -> Self {
        let formant = 2f32.powf(formant_semitones.clamp(-MAX_FORMANT_SEMITONES, MAX_FORMANT_SEMITONES) / 12.0);
        let hop = if matches!(control, Control::Transpose) { COARSE_HOP_SECONDS } else { FINE_HOP_SECONDS };
        let detector = Detector::new(fs, range.0, range.1, hop);
        let p_max = fs / range.0;
        let max_half = MAX_DOWN_SPREAD * p_max;
        let reach = max_half * formant.max(1.0);
        let lag = (max_half + reach.max(0.75 * p_max) + 0.001 * fs + lookahead_s.max(0.0) * fs).ceil() as usize;
        let size = (2 * lag + 4 * max_half as usize + 64).next_power_of_two();
        Self {
            fs,
            detector,
            control,
            transpose,
            formant,
            lag,
            max_half,
            unvoiced_step: (UNVOICED_STEP_SECONDS * fs) as f64,
            fade_step: 1.0 / (VOICING_FADE_SECONDS * fs),
            buf: vec![0.0; size],
            ola: vec![0.0; size],
            weight: vec![0.0; size],
            mask: size - 1,
            t: 0,
            marks: [Mark::default(); MARKS],
            mark_count: 0,
            next_syn: 0.0,
            last_syn: 0.0,
            voicing: 0.0,
        }
    }

    pub fn autotune(fs: f32, c: &AutotuneCfg) -> Self {
        let range = VOICE_RANGES[(c.voice as usize).min(VOICE_RANGES.len() - 1)];
        Self::build(fs, range, c.formant, c.transpose, 0.0, Control::Auto(Box::new(AutoTune::new(c))))
    }

    pub fn note_tune(fs: f32, c: &NoteTuneCfg) -> Self {
        let range = VOICE_RANGES[(c.voice as usize).min(VOICE_RANGES.len() - 1)];
        Self::build(fs, range, c.formant, c.transpose, c.lookahead_ms.clamp(0.0, 400.0) * 0.001, Control::Note(Box::new(NoteTune::new(c, fs))))
    }

    pub fn voice(fs: f32, semitones: f32, formant: f32) -> Self {
        Self::build(fs, VOICE_RANGES[0], formant, semitones, 0.0, Control::Transpose)
    }

    pub fn adopt(&mut self, old: &Shifter) {
        if self.lag != old.lag || self.buf.len() != old.buf.len() {
            return;
        }
        self.detector.adopt(&old.detector);
        self.control.adopt(&old.control);
        self.buf.copy_from_slice(&old.buf);
        self.ola.copy_from_slice(&old.ola);
        self.weight.copy_from_slice(&old.weight);
        self.t = old.t;
        self.marks = old.marks;
        self.mark_count = old.mark_count;
        self.next_syn = old.next_syn;
        self.last_syn = old.last_syn;
        self.voicing = old.voicing;
    }

    pub fn latency(&self) -> usize {
        self.lag
    }

    pub fn readout(&self) -> (f32, f32, f32) {
        match &self.control {
            Control::Auto(a) => (a.detected, a.target, a.scale.key_code()),
            Control::Note(n) => (n.detected, n.target, n.scale.key_code()),
            Control::Transpose => (0.0, 0.0, -1.0),
        }
    }

    #[inline]
    fn at(&self, i: i64) -> f32 {
        if i > self.t || i < 0 || i <= self.t - self.buf.len() as i64 {
            0.0
        } else {
            self.buf[i as usize & self.mask]
        }
    }

    #[inline]
    fn sample_at(&self, position: f64) -> f32 {
        let i = position.floor() as i64;
        let f = (position - i as f64) as f32;
        let (y0, y1, y2, y3) = (self.at(i - 1), self.at(i), self.at(i + 1), self.at(i + 2));
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * f + c2) * f + c1) * f + y1
    }

    fn last_mark(&self) -> Option<Mark> {
        (self.mark_count > 0).then(|| self.marks[(self.mark_count - 1) % MARKS])
    }

    fn push_mark(&mut self, m: Mark) {
        self.marks[self.mark_count % MARKS] = m;
        self.mark_count += 1;
    }

    fn peak_near(&self, around: f64, period: f32) -> f64 {
        let reach = (period * 0.5) as i64;
        let base = around.round() as i64;
        (base - reach..=base + reach).fold(base, |best, i| if self.at(i) > self.at(best) { i } else { best }) as f64
    }

    fn align(&self, reference: f64, nominal: f64, period: f32) -> f64 {
        let reach = (period * 0.25) as i64;
        let span = ((period * 0.5) as i64).min(TAP_STEP * (MAX_TAPS as i64 - 1));
        let count = (span / TAP_STEP + 1) as usize;
        let mut taps = [0f32; MAX_TAPS];
        for (k, tap) in taps.iter_mut().take(count).enumerate() {
            *tap = self.sample_at(reference + (TAP_STEP * k as i64 - span) as f64);
        }
        let base = nominal.round() as i64;
        let score = |d: i64| -> f32 {
            let (mut dot, mut energy) = (0.0, 1e-9);
            for (k, tap) in taps.iter().take(count).enumerate() {
                let v = self.at(base + d + TAP_STEP * k as i64 - span);
                dot += tap * v;
                energy += v * v;
            }
            dot / energy.sqrt()
        };
        let mut coarse = (-reach, f32::MIN);
        for d in (-reach..=reach).step_by(2) {
            let s = score(d);
            if s > coarse.1 {
                coarse = (d, s);
            }
        }
        let around = |d: i64| if d < -reach || d > reach { f32::MIN } else { score(d) };
        let (left, right) = (around(coarse.0 - 1), around(coarse.0 + 1));
        let best = if left > coarse.1 && left >= right {
            (coarse.0 - 1, left)
        } else if right > coarse.1 {
            (coarse.0 + 1, right)
        } else {
            coarse
        };
        let mut offset = 0.0;
        if best.0 > -reach && best.0 < reach {
            let a = if best.0 == coarse.0 {
                left
            } else if best.0 == coarse.0 + 1 {
                coarse.1
            } else {
                around(best.0 - 1)
            };
            let c = if best.0 == coarse.0 {
                right
            } else if best.0 == coarse.0 - 1 {
                coarse.1
            } else {
                around(best.0 + 1)
            };
            let b = best.1;
            let denom = a - 2.0 * b + c;
            if denom.abs() > 1e-12 {
                offset = (0.5 * (a - c) / denom).clamp(-0.5, 0.5) as f64;
            }
        }
        (base + best.0) as f64 + offset
    }

    fn place_marks(&mut self, upto: f64) {
        let head = self.detector.track.head_time();
        for _ in 0..16 {
            let last = self.last_mark().unwrap_or(Mark { at: self.next_syn - self.unvoiced_step, period: 0.0, voiced: false });
            if last.at >= upto {
                return;
            }
            let track = &self.detector.track;
            let f0 = if last.voiced { track.f0_at(last.at) } else { track.f0_at(last.at + self.unvoiced_step) };
            if f0 <= 0.0 {
                let next = last.at + self.unvoiced_step;
                if next > head {
                    return;
                }
                self.push_mark(Mark { at: next, period: 0.0, voiced: false });
                continue;
            }
            let period = self.fs / f0;
            let nominal = if last.voiced { last.at + period as f64 } else { last.at + self.unvoiced_step };
            if nominal + 0.75 * period as f64 > self.t as f64 {
                return;
            }
            let at = if last.voiced { self.align(last.at, nominal, period) } else { self.peak_near(nominal, period) };
            let at = at.max(last.at + 1.0);
            let measured = if last.voiced { (at - last.at) as f32 } else { period };
            let period = if (measured / period - 1.0).abs() < 0.2 { measured } else { period };
            self.push_mark(Mark { at, period, voiced: true });
        }
    }

    fn anchor_before(&self, at: f64, period: f32) -> Option<Mark> {
        let n = self.mark_count.min(MARKS);
        (0..n).map(|k| self.marks[(self.mark_count - 1 - k) % MARKS]).find(|m| m.at <= at + 1.0).filter(|m| m.voiced && at - m.at <= period as f64)
    }

    fn slide_rate(&self, at: f64) -> f32 {
        let track = &self.detector.track;
        let step = SLIDE_SEGMENT_SECONDS * self.fs as f64;
        let end = at + SLIDE_AHEAD_SECONDS * self.fs as f64;
        let mut slowest = f32::MAX;
        let mut sign = 0.0f32;
        let mut later = track.f0_at(end);
        for k in 1..=SLIDE_SEGMENTS {
            let earlier = track.f0_at(end - k as f64 * step);
            if earlier <= 0.0 || later <= 0.0 {
                return 0.0;
            }
            let rate = 12.0 * (later / earlier).log2() / SLIDE_SEGMENT_SECONDS as f32;
            if sign != 0.0 && rate.signum() != sign {
                return 0.0;
            }
            sign = rate.signum();
            slowest = slowest.min(rate.abs());
            later = earlier;
        }
        slowest * sign
    }

    fn synth_mark(&mut self) {
        let m = self.next_syn;
        let dt = ((m - self.last_syn) / self.fs as f64) as f32;
        self.last_syn = m;
        let f0 = self.detector.track.f0_at(m);
        let anchor = if f0 > 0.0 { self.anchor_before(m, self.fs / f0) } else { None };
        let slope = if f0 > 0.0 && matches!(self.control, Control::Auto(_)) { self.slide_rate(m) } else { 0.0 };
        let Some(anchor) = anchor else {
            if let Control::Auto(a) = &mut self.control {
                a.unvoiced();
            }
            self.next_syn += self.unvoiced_step;
            return;
        };
        let track = &self.detector.track;
        let shift = match &mut self.control {
            Control::Transpose => 0.0,
            Control::Auto(a) => {
                let midi = a.scale.midi(f0);
                a.shift(midi, slope, dt)
            }
            Control::Note(n) => n.shift(m, f0, track, self.fs, dt),
        };
        let ratio = 2f32.powf((shift + self.transpose) / 12.0).clamp(0.5, 2.0);
        let p_in = anchor.period;
        let p_out = p_in / ratio;
        let half = p_in.max(p_out.min(MAX_DOWN_SPREAD * p_in)).min(self.max_half);
        let first = (m - half as f64).ceil() as i64;
        let last = (m + half as f64).floor() as i64;
        let spread = self.formant as f64;
        let start = first.max(self.t - self.lag as i64);
        let step = std::f64::consts::PI / half as f64;
        let (step_sin, step_cos) = step.sin_cos();
        let (mut sin, mut cos) = (step * (start as f64 - m)).sin_cos();
        for o in start..=last {
            let rel = o as f64 - m;
            let w = (0.5 + 0.5 * cos) as f32;
            let v = self.sample_at(anchor.at + rel * spread);
            let slot = o as usize & self.mask;
            self.ola[slot] += v * w;
            self.weight[slot] += w;
            (sin, cos) = (sin * step_cos + cos * step_sin, cos * step_cos - sin * step_sin);
        }
        self.next_syn += p_out as f64;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.buf[self.t as usize & self.mask] = x;
        self.detector.push(x);
        let s = self.t - self.lag as i64;
        let ahead = s as f64 + self.max_half as f64 + 1.0;
        let mut guard = 0;
        while self.next_syn <= ahead && guard < 4 {
            self.place_marks(self.next_syn + 1.0);
            self.synth_mark();
            guard += 1;
        }
        self.t += 1;
        if s < 0 {
            return 0.0;
        }
        let slot = s as usize & self.mask;
        let wsum = self.weight[slot];
        let wet = self.ola[slot] / wsum.max(1.0);
        self.ola[slot] = 0.0;
        self.weight[slot] = 0.0;
        let voiced = wsum > 0.0 && self.detector.track.voiced_at(s as f64);
        self.voicing = if voiced { (self.voicing + self.fade_step).min(1.0) } else { (self.voicing - self.fade_step).max(0.0) };
        let dry = self.buf[slot];
        dry + (wet - dry) * self.voicing
    }
}
