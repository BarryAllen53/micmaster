use super::filters::Biquad;
use super::pitch::Yin;
use super::{mean, time_coef};
use crate::config::SmartMixCfg;

pub const MIC_CHOICES: &[&str] = &[
    "Automatic (from the device name and your voice)",
    "Headset or close-talk microphone",
    "Laptop, webcam or array microphone",
    "Condenser microphone (studio, USB)",
    "Dynamic microphone (broadcast, stage)",
    "Phone or Bluetooth headset (narrow band)",
    "Not specified (no microphone correction)",
];

pub const MIC_LABELS: [&str; 6] = ["not specified", "headset", "laptop or array", "condenser", "dynamic", "phone or Bluetooth"];

const VOICE_LOW_HZ: f32 = 70.0;
const VOICE_HIGH_HZ: f32 = 700.0;
const CENTER_HZ: f32 = 150.0;
const REGISTER_SPAN: f32 = 8.0;
const LEARN_SECONDS: f32 = 2.0;
const KNOWN_PITCHED_SECONDS: f32 = 0.3;
const CLASSIFY_SECONDS: f32 = 6.0;
const POWER_SECONDS: f32 = 3.0;
const NOISE_SECONDS: f32 = 1.0;
const SLEW: f32 = 0.012;
const BANDS: usize = 7;
const EDGES: [(f32, f32); BANDS] = [(40.0, 120.0), (120.0, 300.0), (300.0, 800.0), (800.0, 2500.0), (2500.0, 5000.0), (5000.0, 9000.0), (9000.0, 16000.0)];
const REFERENCE: usize = 3;
const FILTERS: usize = 6;
const HPF_BELOW_F0: f32 = 0.7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mic {
    Flat,
    Headset,
    Laptop,
    Condenser,
    Dynamic,
    Narrowband,
}

impl Mic {
    pub fn index(self) -> usize {
        self as usize
    }

    fn from_choice(choice: u8) -> Option<Mic> {
        match choice {
            1 => Some(Mic::Headset),
            2 => Some(Mic::Laptop),
            3 => Some(Mic::Condenser),
            4 => Some(Mic::Dynamic),
            5 => Some(Mic::Narrowband),
            6 => Some(Mic::Flat),
            _ => None,
        }
    }

    fn profile(self) -> Profile {
        match self {
            Mic::Flat => Profile { hpf: 0.0, mud: 0.0, body: 0.0, presence: 0.0, harsh: 0.0, air: 0.0, resonance: 1.0 },
            Mic::Headset => Profile { hpf: 25.0, mud: -2.0, body: -1.5, presence: 1.0, harsh: -1.0, air: 2.0, resonance: 1.2 },
            Mic::Laptop => Profile { hpf: 45.0, mud: -1.0, body: 1.5, presence: 2.5, harsh: -1.0, air: 2.0, resonance: 1.5 },
            Mic::Condenser => Profile { hpf: 0.0, mud: -1.0, body: 0.0, presence: -0.5, harsh: -2.0, air: -0.5, resonance: 1.0 },
            Mic::Dynamic => Profile { hpf: 0.0, mud: 0.0, body: 0.5, presence: 2.0, harsh: 0.0, air: 2.5, resonance: 0.8 },
            Mic::Narrowband => Profile { hpf: 40.0, mud: -1.0, body: 1.0, presence: 1.5, harsh: 0.0, air: 0.0, resonance: 1.3 },
        }
    }
}

struct Profile {
    hpf: f32,
    mud: f32,
    body: f32,
    presence: f32,
    harsh: f32,
    air: f32,
    resonance: f32,
}

pub fn mic_from_name(name: &str) -> Option<Mic> {
    let n = name.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| n.contains(w));
    let word = |words: &[&str]| n.split(|c: char| !c.is_alphanumeric()).any(|t| words.contains(&t));
    if any(&["hands-free", "handsfree", "bluetooth", "ag audio"]) || word(&["hfp", "sco"]) {
        Some(Mic::Narrowband)
    } else if any(&["headset", "headphone", "earphone", "earbud", "airpods", "buds", "arctis", "kraken", "hyperx cloud", "virtuoso", "gaming"]) {
        Some(Mic::Headset)
    } else if any(&["sm58", "sm57", "sm7", "podmic", "procaster", "podcaster", "re20", "mv7", "q2u", "atr2100", "dynamic"]) {
        Some(Mic::Dynamic)
    } else if any(&["condenser", "yeti", "at2020", "nt-usb", "snowball", "seiren", "quadcast", "fifine", "maono", "rode", "usb microphone", "usb mic"]) {
        Some(Mic::Condenser)
    } else if any(&["array", "built-in", "builtin", "internal", "integrated", "webcam", "camera", "laptop", "smart sound", "dmic", "digital mic"]) {
        Some(Mic::Laptop)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Features {
    pub low: f32,
    pub high: f32,
    pub air: f32,
    pub snr: f32,
    pub air_known: bool,
}

pub fn classify(f: &Features) -> Mic {
    if f.air_known && f.high < -30.0 && f.air < -35.0 {
        Mic::Narrowband
    } else if f.snr < 20.0 || f.low < -9.0 {
        Mic::Laptop
    } else if f.low > -1.0 {
        Mic::Headset
    } else if f.air > -26.0 && f.snr >= 28.0 {
        Mic::Condenser
    } else {
        Mic::Flat
    }
}

pub fn register_of(f0: f32) -> f32 {
    if f0 <= 0.0 {
        return 0.0;
    }
    (12.0 * (f0 / CENTER_HZ).log2() / REGISTER_SPAN).clamp(-1.0, 1.0)
}

pub fn register_name(f0: f32) -> &'static str {
    match f0 {
        f if f <= 0.0 => "not known yet",
        f if f < 125.0 => "low",
        f if f < 190.0 => "medium",
        _ => "high",
    }
}

struct Meter {
    hp: Biquad,
    lp: Biquad,
    power: f32,
    valid: bool,
}

pub struct Analyzer {
    yin: Yin,
    meters: Vec<Meter>,
    f0_log: f32,
    voiced: u32,
    voiced_pitched: u32,
    noise: f32,
    total: f32,
    power_coef: f32,
    noise_coef: f32,
    learn: f32,
}

impl Analyzer {
    fn new(fs: f32) -> Self {
        let cap = fs * 0.46;
        Self {
            yin: Yin::new(fs, VOICE_LOW_HZ, VOICE_HIGH_HZ),
            meters: EDGES
                .iter()
                .map(|&(lo, hi)| Meter { hp: Biquad::highpass(fs, lo, 0.707), lp: Biquad::lowpass(fs, hi.min(cap), 0.707), power: 0.0, valid: hi <= cap })
                .collect(),
            f0_log: CENTER_HZ.log2(),
            voiced: 0,
            voiced_pitched: 0,
            noise: 0.0,
            total: 0.0,
            power_coef: time_coef(fs, POWER_SECONDS * 1000.0),
            noise_coef: time_coef(fs, NOISE_SECONDS * 1000.0),
            learn: 1.0 / (LEARN_SECONDS * fs),
        }
    }

    fn adopt(&mut self, old: &Analyzer) {
        self.yin.adopt(&old.yin);
        for (m, o) in self.meters.iter_mut().zip(old.meters.iter()) {
            m.power = o.power;
        }
        self.f0_log = old.f0_log;
        self.voiced = old.voiced;
        self.voiced_pitched = old.voiced_pitched;
        self.noise = old.noise;
        self.total = old.total;
    }

    #[inline]
    fn process(&mut self, m: f32, speaking: bool, silent: bool) {
        self.yin.push(m);
        let k = self.power_coef;
        let mut band_out = [0.0f32; BANDS];
        if speaking {
            for (m_, out) in self.meters.iter_mut().zip(band_out.iter_mut()) {
                if m_.valid {
                    *out = m_.lp.process(m_.hp.process(m));
                }
            }
            for (m_, v) in self.meters.iter_mut().zip(band_out.iter()) {
                m_.power = k * m_.power + (1.0 - k) * v * v;
            }
            self.total = k * self.total + (1.0 - k) * m * m;
            self.voiced = self.voiced.saturating_add(1);
            let f0 = self.yin.f0;
            if f0 > 0.0 {
                let rate = self.learn.max(1.0 / (self.voiced_pitched as f32 + 1.0));
                self.f0_log += rate * (f0.log2() - self.f0_log);
                self.voiced_pitched = self.voiced_pitched.saturating_add(1);
            }
        } else if silent {
            self.noise = self.noise_coef * self.noise + (1.0 - self.noise_coef) * m * m;
        }
    }

    pub fn f0(&self, fs: f32) -> f32 {
        if (self.voiced_pitched as f32) < KNOWN_PITCHED_SECONDS * fs {
            0.0
        } else {
            self.f0_log.exp2()
        }
    }

    fn features(&self, fs: f32) -> Option<Features> {
        if (self.voiced as f32) < CLASSIFY_SECONDS * fs {
            return None;
        }
        let rel = |i: usize| 10.0 * (self.meters[i].power.max(1e-14) / self.meters[REFERENCE].power.max(1e-14)).log10();
        let low = 10.0 * ((self.meters[0].power + self.meters[1].power).max(1e-14) / self.meters[REFERENCE].power.max(1e-14)).log10();
        let snr = 10.0 * (self.total.max(1e-14) / self.noise.max(1e-14)).log10();
        let air_known = self.meters[5].valid && self.meters[6].valid;
        Some(Features { low, high: if self.meters[5].valid { rel(5) } else { 0.0 }, air: if air_known { rel(6) } else { 0.0 }, snr, air_known })
    }
}

pub struct SmartMix {
    enabled: bool,
    fs: f32,
    strength: f32,
    follow_register: bool,
    follow_mic: bool,
    fixed: Option<Mic>,
    named: Option<Mic>,
    analyzer: Analyzer,
    filters: Vec<[Biquad; FILTERS]>,
    current: [f32; FILTERS],
    mic: Mic,
}

impl SmartMix {
    pub fn new(fs: f32, c: &SmartMixCfg, channels: usize, device: &str) -> Self {
        let mut s = Self {
            enabled: c.enabled,
            fs,
            strength: c.strength.clamp(0.0, 1.0),
            follow_register: c.follow_register,
            follow_mic: c.follow_mic,
            fixed: Mic::from_choice(c.mic_type),
            named: mic_from_name(device),
            analyzer: Analyzer::new(fs),
            filters: vec![[Biquad::highpass(fs, 45.0, 0.707); FILTERS]; channels],
            current: [0.0; FILTERS],
            mic: Mic::Flat,
        };
        s.current[0] = 45.0;
        s.mic = s.fixed.or(s.named).unwrap_or(Mic::Flat);
        s.rebuild();
        s
    }

    pub fn adopt(&mut self, old: &SmartMix) {
        self.analyzer.adopt(&old.analyzer);
        self.current = old.current;
        for (set, before) in self.filters.iter_mut().zip(old.filters.iter()) {
            *set = *before;
        }
        self.rebuild();
    }

    pub fn mic(&self) -> Mic {
        self.mic
    }

    pub fn f0(&self) -> f32 {
        self.analyzer.f0(self.fs)
    }

    pub fn register(&self) -> f32 {
        register_of(self.f0())
    }

    pub fn deess_hz(&self) -> f32 {
        let reg = if self.follow_register { self.register() } else { 0.0 };
        let base = 6800.0 * (0.35 * reg).exp2();
        if self.mic == Mic::Narrowband {
            base.min(3300.0)
        } else {
            base
        }
    }

    pub fn resonance_scale(&self) -> f32 {
        if self.enabled && self.follow_mic {
            self.mic.profile().resonance
        } else {
            1.0
        }
    }

    fn decide_mic(&self) -> Mic {
        if let Some(m) = self.fixed {
            return m;
        }
        let measured = self.analyzer.features(self.fs).map(|f| classify(&f));
        match (measured, self.named) {
            (Some(Mic::Narrowband), _) => Mic::Narrowband,
            (_, Some(n)) => n,
            (Some(m), None) => m,
            (None, None) => Mic::Flat,
        }
    }

    fn targets(&self) -> [f32; FILTERS] {
        let p = if self.follow_mic { self.mic.profile() } else { Mic::Flat.profile() };
        let reg = if self.follow_register { self.register() } else { 0.0 };
        let low = (-reg).max(0.0);
        let high = reg.max(0.0);
        let s = self.strength;
        let f0 = self.f0();
        let hpf_register = if self.follow_register && f0 > 0.0 { (f0 * 0.4).min(60.0) } else { 0.0 };
        let hpf = 45.0 + s * (hpf_register + p.hpf);
        [
            if f0 > 0.0 { hpf.min((f0 * HPF_BELOW_F0).max(45.0)) } else { hpf },
            s * (p.mud - 1.5 * low + 0.4 * high),
            s * (p.body - 0.8 * low + 1.2 * high),
            s * (p.presence + 2.0 * low - 1.2 * high),
            s * (p.harsh - 0.8 * high),
            s * (p.air + 1.0 * low - 1.0 * high),
        ]
    }

    fn shapes(&self) -> [Biquad; FILTERS] {
        let fs = self.fs;
        let c = &self.current;
        [
            Biquad::highpass(fs, c[0], 0.707),
            Biquad::peak(fs, 300.0, 1.0, c[1]),
            Biquad::low_shelf(fs, 160.0, 0.7, c[2]),
            Biquad::peak(fs, 3200.0, 0.9, c[3]),
            Biquad::peak(fs, 5600.0, 1.2, c[4]),
            Biquad::high_shelf(fs, 10000.0, 0.7, c[5]),
        ]
    }

    fn rebuild(&mut self) {
        let next = self.shapes();
        for set in &mut self.filters {
            for (f, n) in set.iter_mut().zip(next.iter()) {
                *f = f.retuned(n);
            }
        }
    }

    pub fn update(&mut self) {
        if !self.enabled {
            return;
        }
        self.mic = self.decide_mic();
        let target = self.targets();
        for (c, t) in self.current.iter_mut().zip(target.iter()) {
            *c += (t - *c) * SLEW;
        }
        self.rebuild();
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], speaking: bool, silent: bool) {
        if !self.enabled {
            return;
        }
        let m = mean(x);
        self.analyzer.process(m, speaking, silent);
        for (v, set) in x.iter_mut().zip(self.filters.iter_mut()) {
            *v = set.iter_mut().fold(*v, |acc, f| f.process(acc));
        }
    }
}
