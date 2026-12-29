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

pub const KEY_NAMES: &[&str] = &["C", "C sharp", "D", "D sharp", "E", "F", "F sharp", "G", "G sharp", "A", "A sharp", "B", "Automatic (found from your singing)"];
pub const AUTO_KEY: u8 = 12;
pub const CUSTOM_SCALE: usize = 10;
pub const VOICE_RANGES: [(f32, f32); 4] = [(70.0, 900.0), (65.0, 400.0), (90.0, 750.0), (160.0, 1100.0)];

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
const MAJOR_PROFILE: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR_PROFILE: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
const DIATONIC: [usize; 7] = [0, 2, 4, 5, 7, 9, 11];
const RELATIVE_MINOR: usize = 9;
const KEY_MEMORY_SECONDS: f32 = 40.0;
const KEY_EVIDENCE_SECONDS: f32 = 4.0;
const KEY_CHECK_SECONDS: f32 = 0.5;
const KEY_FIRST_SHARE: f32 = 0.85;
const KEY_SWITCH_MARGIN: f32 = 0.04;
const SET_TIE: f32 = 0.02;
const EXTRA_SHARE: f32 = 0.04;
const OUTSIDE_PENALTY: f32 = 0.4;
const HYSTERESIS_SHARE: f32 = 0.0035;
const MAX_HYSTERESIS: f32 = 0.2;

#[derive(Clone, Copy)]
pub struct Grid {
    cents: [f32; MAX_GRID],
    len: usize,
    tonic: f32,
    loose: bool,
    pub hysteresis: f32,
}

impl Grid {
    pub fn new(scale: usize, key: u8, tonic_cents: f32, custom_notes: u16) -> Self {
        let mut v: Vec<f32> = Vec::with_capacity(MAX_GRID);
        let mut tonic = (key % 12) as f32;
        if scale == CUSTOM_SCALE {
            tonic = 0.0;
            v.extend((0..12).filter(|i| custom_notes >> i & 1 == 1).map(|i| i as f32 * 100.0));
        } else if scale == QUARTER_TONES {
            v.extend((0..24).map(|i| i as f32 * 50.0));
        } else if scale == ALL_COMMAS {
            v.extend((0..53).map(|i| i as f32 * 1200.0 / COMMAS));
        } else if (FIRST_MAKAM..FIRST_MAKAM + MAKAMS.len()).contains(&scale) {
            let mut commas = 0u32;
            for step in MAKAMS[scale - FIRST_MAKAM] {
                v.push(commas as f32 * 1200.0 / COMMAS);
                commas += *step as u32;
            }
        } else {
            v.extend(SCALE_STEPS[scale.min(SCALE_STEPS.len() - 1)].iter().map(|s| *s as f32 * 100.0));
        }
        if v.is_empty() {
            v.extend((0..12).map(|i| i as f32 * 100.0));
        }
        v.truncate(MAX_GRID);
        let mut cents = [0.0; MAX_GRID];
        cents[..v.len()].copy_from_slice(&v);
        let mut gap = 1200.0f32;
        for i in 0..v.len() {
            let next = if i + 1 < v.len() { v[i + 1] } else { v[0] + 1200.0 };
            gap = gap.min(next - v[i]);
        }
        Self { cents, len: v.len(), tonic: tonic + tonic_cents.clamp(-50.0, 50.0) * 0.01, loose: false, hysteresis: (gap * HYSTERESIS_SHARE).min(MAX_HYSTERESIS) }
    }

    fn loose(mut self) -> Self {
        self.loose = true;
        self
    }

    fn inside(&self, note: f32) -> bool {
        let pos = ((note - self.tonic).rem_euclid(12.0) * 100.0) % 1200.0;
        self.cents[..self.len].iter().any(|g| (pos - g).abs() < 1.0 || (pos - g - 1200.0).abs() < 1.0)
    }

    pub fn cost(&self, m: f32, note: f32) -> f32 {
        (m - note).abs() + if self.loose && !self.inside(note) { OUTSIDE_PENALTY } else { 0.0 }
    }

    pub fn chromatic(tonic_cents: f32) -> Self {
        Self::new(0, 0, tonic_cents, 0)
    }

    pub fn nearest(&self, m: f32) -> f32 {
        let rel = m - self.tonic;
        let octave = (rel / 12.0).floor();
        let pos = (rel - octave * 12.0) * 100.0;
        let grid = &self.cents[..self.len];
        let mut best = (f32::MAX, 0.0);
        for g in grid.iter().copied().chain([grid[0] + 1200.0, grid[self.len - 1] - 1200.0]) {
            if (pos - g).abs() < best.0 {
                best = ((pos - g).abs(), g);
            }
        }
        let scaled = self.tonic + octave * 12.0 + best.1 * 0.01;
        if !self.loose {
            return scaled;
        }
        let semitone = self.tonic + (m - self.tonic).round();
        if self.cost(m, semitone) < self.cost(m, scaled) {
            semitone
        } else {
            scaled
        }
    }
}

fn correlation(weights: &[f32; 12], profile: &[f32; 12], tonic: usize) -> f32 {
    let wm = weights.iter().sum::<f32>() / 12.0;
    let pm = profile.iter().sum::<f32>() / 12.0;
    let (mut num, mut a, mut b) = (0.0, 0.0, 0.0);
    for (i, p) in profile.iter().enumerate() {
        let w = weights[(i + tonic) % 12] - wm;
        let q = p - pm;
        num += w * q;
        a += w * w;
        b += q * q;
    }
    if a <= 0.0 || b <= 0.0 {
        0.0
    } else {
        num / (a * b).sqrt()
    }
}

fn share(weights: &[f32; 12], total: f32, set: usize) -> f32 {
    DIATONIC.iter().map(|d| weights[(set + d) % 12]).sum::<f32>() / total.max(1e-9)
}

fn set_mask(set: usize) -> u16 {
    DIATONIC.iter().fold(0, |m, d| m | 1 << ((set + d) % 12))
}

pub struct KeyFinder {
    weights: [f32; 12],
    total: f32,
    clock: f32,
    set: Option<usize>,
    mask: u16,
}

impl KeyFinder {
    pub fn new() -> Self {
        Self { weights: [0.0; 12], total: 0.0, clock: 0.0, set: None, mask: 0 }
    }

    pub fn adopt(&mut self, old: &KeyFinder) {
        self.weights = old.weights;
        self.total = old.total;
        self.clock = old.clock;
        self.set = old.set;
        self.mask = old.mask;
    }

    fn tied(&self, set: usize) -> impl Iterator<Item = usize> + '_ {
        let level = share(&self.weights, self.total, set) - SET_TIE;
        (0..12).filter(move |k| *k == set || share(&self.weights, self.total, *k) >= level)
    }

    pub fn code(&self) -> f32 {
        let Some(set) = self.set else { return -1.0 };
        let mut best = (set as f32, f32::MIN);
        for k in self.tied(set) {
            let minor = (k + RELATIVE_MINOR) % 12;
            for (code, score) in [(k as f32, correlation(&self.weights, &MAJOR_PROFILE, k)), ((minor + 12) as f32, correlation(&self.weights, &MINOR_PROFILE, minor))] {
                if score > best.1 {
                    best = (code, score);
                }
            }
        }
        best.0
    }

    pub fn grid(&self, tonic_cents: f32) -> Grid {
        match self.set {
            Some(_) => Grid::new(CUSTOM_SCALE, 0, tonic_cents, self.mask).loose(),
            None => Grid::chromatic(tonic_cents),
        }
    }

    pub fn observe(&mut self, m: f32, dt: f32) -> bool {
        let keep = (-dt / KEY_MEMORY_SECONDS).exp();
        self.weights.iter_mut().for_each(|w| *w *= keep);
        self.total *= keep;
        let w = dt * (1.0 - 2.0 * (m - m.round()).abs());
        self.weights[(m.round() as i32).rem_euclid(12) as usize] += w;
        self.total += w;
        self.clock += dt;
        if self.clock < KEY_CHECK_SECONDS {
            return false;
        }
        self.clock = 0.0;
        if self.total < KEY_EVIDENCE_SECONDS {
            return false;
        }
        let rank = |set: usize| share(&self.weights, self.total, set);
        let best = (0..12).map(|k| (k, rank(k))).fold((0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a });
        let set = match self.set {
            None if best.1 >= KEY_FIRST_SHARE => best.0,
            Some(current) if current != best.0 && best.1 > rank(current) + KEY_SWITCH_MARGIN => best.0,
            Some(current) => current,
            None => return false,
        };
        let extra = (0..12).filter(|k| self.weights[*k] >= EXTRA_SHARE * self.total).fold(0, |m, k| m | 1 << k);
        let mask = self.tied(set).fold(extra, |m, k| m | set_mask(k));
        let changed = self.set != Some(set) || self.mask != mask;
        self.set = Some(set);
        self.mask = mask;
        changed
    }
}
