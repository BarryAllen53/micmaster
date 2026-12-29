use crate::config::{ChannelMode, CompressorCfg, Config, DynBand, EqBand, EqKind, FxCfg, ReverbCfg, REVERB_PRESETS};
use crate::dsp::fx::{KEY_NAMES, SCALE_NAMES};
use crate::dsp::smart::MIC_CHOICES;
use crate::recorder::{MAX_KBPS, MIN_KBPS};

type Getter = Box<dyn Fn(&Config) -> f32>;
type Setter = Box<dyn Fn(&mut Config, f32)>;
type FlagGetter = Box<dyn Fn(&Config) -> bool>;
type FlagSetter = Box<dyn Fn(&mut Config, bool)>;

pub enum Kind {
    Number { min: f32, max: f32, unit: &'static str, decimals: usize },
    Choice(&'static [&'static str]),
}

pub struct Param {
    pub name: String,
    pub kind: Kind,
    pub needs_restart: bool,
    get: Getter,
    set: Setter,
}

pub struct Toggle {
    get: FlagGetter,
    set: FlagSetter,
}

pub struct Section {
    pub name: String,
    pub toggle: Option<Toggle>,
    pub params: Vec<Param>,
    pub fx: bool,
    reset: Box<dyn Fn(&mut Config)>,
}

const ON_OFF: &[&str] = &["Off", "On"];
const EQ_TYPES: &[&str] = &["Peak", "Low shelf", "High shelf", "Low pass", "High pass"];
const NOTES: &[&str] = &["C", "C sharp", "D", "D sharp", "E", "F", "F sharp", "G", "G sharp", "A", "A sharp", "B"];
const VOCODER_CARRIERS: &[&str] = &["Sawtooth (robot choir)", "Square (hollow)", "Major chord", "Minor chord", "Noise (whisper)"];
const SPIN_DIRECTIONS: &[&str] = &["Clockwise", "Counter-clockwise", "Back and forth, left to right"];
const GATE_PATTERNS: &[&str] = &["Straight eighths", "Syncopated", "Triplet stutter", "Long and short"];
const TELEPHONE_STYLES: &[&str] = &["Telephone", "AM radio", "Megaphone", "Walkie-talkie"];
const CHANNELS: &[&str] = &[
    "Automatic (all channels of the microphone)",
    "Mono (all channels mixed)",
    "Stereo",
    "5.1 surround",
    "7.1 surround",
    "Channel 1 only",
    "Channel 2 only",
    "Channel 3 only",
    "Channel 4 only",
    "Channel 5 only",
    "Channel 6 only",
    "Channel 7 only",
    "Channel 8 only",
];

fn channel_index(m: ChannelMode) -> f32 {
    match m {
        ChannelMode::Automatic => 0.0,
        ChannelMode::Mono => 1.0,
        ChannelMode::Stereo => 2.0,
        ChannelMode::Surround51 => 3.0,
        ChannelMode::Surround71 => 4.0,
        ChannelMode::Single(n) => 5.0 + n as f32,
    }
}

fn channel_mode(v: f32) -> ChannelMode {
    match v.round() as i32 {
        1 => ChannelMode::Mono,
        2 => ChannelMode::Stereo,
        3 => ChannelMode::Surround51,
        4 => ChannelMode::Surround71,
        n if n >= 5 => ChannelMode::Single((n - 5).min(7) as u8),
        _ => ChannelMode::Automatic,
    }
}

fn switch(name: &str, get: fn(&Config) -> bool, set: fn(&mut Config, bool)) -> Param {
    Param::choice(name, ON_OFF, Box::new(move |c| if get(c) { 1.0 } else { 0.0 }), Box::new(move |c, v| set(c, v.round() >= 1.0)))
}

fn fmt_num(v: f32, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.starts_with('-') && s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') {
        s.trim_start_matches('-').to_string()
    } else {
        s
    }
}

impl Param {
    fn number(name: &str, min: f32, max: f32, unit: &'static str, decimals: usize, get: Getter, set: Setter) -> Self {
        Self { name: name.to_string(), kind: Kind::Number { min, max, unit, decimals }, needs_restart: false, get, set }
    }

    fn choice(name: &str, options: &'static [&'static str], get: Getter, set: Setter) -> Self {
        Self { name: name.to_string(), kind: Kind::Choice(options), needs_restart: false, get, set }
    }

    fn restart(mut self) -> Self {
        self.needs_restart = true;
        self
    }

    pub fn value_text(&self, cfg: &Config) -> String {
        let v = (self.get)(cfg);
        match &self.kind {
            Kind::Number { decimals, .. } => fmt_num(v, *decimals),
            Kind::Choice(options) => options.get(v.round().max(0.0) as usize).copied().unwrap_or("?").to_string(),
        }
    }

    pub fn list_text(&self, cfg: &Config) -> String {
        match &self.kind {
            Kind::Number { min, max, unit, decimals } => {
                format!("{}: {} {} (range {} to {})", self.name, self.value_text(cfg), unit, fmt_num(*min, *decimals), fmt_num(*max, *decimals))
            }
            Kind::Choice(_) if self.is_switch() => format!("{}: {}", self.name, self.value_text(cfg)),
            Kind::Choice(options) => format!("{}: {} (choices: {})", self.name, self.value_text(cfg), options.join(", ")),
        }
    }

    pub fn is_switch(&self) -> bool {
        matches!(self.kind, Kind::Choice(options) if options == ON_OFF)
    }

    pub fn choices(&self) -> Option<&'static [&'static str]> {
        match self.kind {
            Kind::Choice(options) => Some(options),
            Kind::Number { .. } => None,
        }
    }

    pub fn choice_index(&self, cfg: &Config) -> usize {
        (self.get)(cfg).round().max(0.0) as usize
    }

    pub fn set_choice(&self, cfg: &mut Config, index: usize) {
        if let Some(options) = self.choices() {
            if index < options.len() {
                (self.set)(cfg, index as f32);
            }
        }
    }

    pub fn apply(&self, cfg: &mut Config, text: &str) -> Result<(), String> {
        let text = text.trim();
        match &self.kind {
            Kind::Number { min, max, unit, decimals } => {
                let cleaned: String =
                    text.replace(['\u{2212}', '\u{2013}'], "-").replace(',', ".").chars().filter(|c| c.is_ascii_digit() || *c == '-' || *c == '+' || *c == '.').collect();
                let v: f32 = cleaned
                    .parse()
                    .map_err(|_| format!("\"{text}\" is not a number. Type a number between {} and {} {unit}.", fmt_num(*min, *decimals), fmt_num(*max, *decimals)))?;
                if !(v >= *min && v <= *max) {
                    return Err(format!("{} must be between {} and {} {unit}.", self.name, fmt_num(*min, *decimals), fmt_num(*max, *decimals)));
                }
                (self.set)(cfg, v);
            }
            Kind::Choice(options) => {
                let lower = text.to_lowercase();
                let idx = text
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n >= 1 && *n <= options.len())
                    .map(|n| n - 1)
                    .or_else(|| options.iter().position(|o| o.to_lowercase() == lower))
                    .or_else(|| (!lower.is_empty()).then(|| options.iter().position(|o| o.to_lowercase().starts_with(&lower))).flatten())
                    .ok_or_else(|| format!("\"{text}\" is not a valid choice. Choices are: {}.", options.join(", ")))?;
                (self.set)(cfg, idx as f32);
            }
        }
        Ok(())
    }
}

impl Section {
    fn new(name: &str, params: Vec<Param>, reset: Box<dyn Fn(&mut Config)>) -> Self {
        Self { name: name.to_string(), toggle: None, params, fx: false, reset }
    }

    fn fx(mut self) -> Self {
        self.fx = true;
        self
    }

    fn toggle(mut self, get: FlagGetter, set: FlagSetter) -> Self {
        self.toggle = Some(Toggle { get, set });
        self
    }

    pub fn is_enabled(&self, cfg: &Config) -> Option<bool> {
        self.toggle.as_ref().map(|t| (t.get)(cfg))
    }

    pub fn set_enabled(&self, cfg: &mut Config, on: bool) {
        if let Some(t) = &self.toggle {
            (t.set)(cfg, on);
        }
    }

    pub fn reset(&self, cfg: &mut Config) {
        (self.reset)(cfg);
    }

    pub fn title(&self, cfg: &Config) -> String {
        match self.is_enabled(cfg) {
            Some(true) => format!("{} (on)", self.name),
            Some(false) => format!("{} (off)", self.name),
            None => self.name.clone(),
        }
    }
}

macro_rules! num {
    ($name:expr, $min:expr, $max:expr, $unit:expr, $dec:expr, |$c:ident| $($field:tt)+) => {
        Param::number($name, $min, $max, $unit, $dec, Box::new(|$c: &Config| $($field)+), Box::new(|$c: &mut Config, v: f32| $($field)+ = v))
    };
}

macro_rules! flag {
    ($name:expr, |$c:ident| $($field:tt)+) => {
        Param::choice($name, ON_OFF, Box::new(|$c: &Config| if $($field)+ { 1.0 } else { 0.0 }), Box::new(|$c: &mut Config, v: f32| $($field)+ = v >= 0.5))
    };
}

macro_rules! toggle {
    ($section:expr, |$c:ident| $($field:tt)+) => {
        $section.toggle(Box::new(|$c: &Config| $($field)+), Box::new(|$c: &mut Config, on: bool| $($field)+ = on))
    };
}

fn compressor_params(prefix: &str, pick: fn(&Config) -> &CompressorCfg, pick_mut: fn(&mut Config) -> &mut CompressorCfg) -> Vec<Param> {
    let p = |label: &str| if prefix.is_empty() { label.to_string() } else { format!("{prefix} {}", label.to_lowercase()) };
    vec![
        Param::number(&p("Threshold"), -60.0, 0.0, "dB", 1, Box::new(move |c| pick(c).threshold_db), Box::new(move |c, v| pick_mut(c).threshold_db = v)),
        Param::number(&p("Ratio"), 1.0, 20.0, "to 1", 1, Box::new(move |c| pick(c).ratio), Box::new(move |c, v| pick_mut(c).ratio = v)),
        Param::number(&p("Knee"), 0.0, 24.0, "dB", 1, Box::new(move |c| pick(c).knee_db), Box::new(move |c, v| pick_mut(c).knee_db = v)),
        Param::number(&p("Attack"), 0.1, 200.0, "ms", 1, Box::new(move |c| pick(c).attack_ms), Box::new(move |c, v| pick_mut(c).attack_ms = v)),
        Param::number(&p("Release"), 5.0, 2000.0, "ms", 0, Box::new(move |c| pick(c).release_ms), Box::new(move |c, v| pick_mut(c).release_ms = v)),
        Param::number(&p("Makeup gain"), 0.0, 24.0, "dB", 1, Box::new(move |c| pick(c).makeup_db), Box::new(move |c, v| pick_mut(c).makeup_db = v)),
    ]
}

fn kind_index(k: EqKind) -> f32 {
    match k {
        EqKind::Peak => 0.0,
        EqKind::LowShelf => 1.0,
        EqKind::HighShelf => 2.0,
        EqKind::LowPass => 3.0,
        EqKind::HighPass => 4.0,
    }
}

fn kind_from(v: f32) -> EqKind {
    match v.round() as i32 {
        1 => EqKind::LowShelf,
        2 => EqKind::HighShelf,
        3 => EqKind::LowPass,
        4 => EqKind::HighPass,
        _ => EqKind::Peak,
    }
}

fn dynamic_eq_params(cfg: &Config) -> Vec<Param> {
    let mut out = Vec::new();
    for i in 0..cfg.dynamic_eq.bands.len() {
        let band = move |c: &Config| c.dynamic_eq.bands.get(i).cloned().unwrap_or_default();
        let edit = move |c: &mut Config, f: &dyn Fn(&mut DynBand)| {
            if let Some(b) = c.dynamic_eq.bands.get_mut(i) {
                f(b);
            }
        };
        let n = i + 1;
        out.push(Param::choice(
            &format!("Band {n} active"),
            ON_OFF,
            Box::new(move |c| if band(c).enabled { 1.0 } else { 0.0 }),
            Box::new(move |c, v| edit(c, &|b| b.enabled = v >= 0.5)),
        ));
        out.push(Param::number(
            &format!("Band {n} frequency"),
            40.0,
            16000.0,
            "Hz",
            0,
            Box::new(move |c| band(c).frequency),
            Box::new(move |c, v| edit(c, &|b| b.frequency = v)),
        ));
        out.push(Param::number(
            &format!("Band {n} Q (width, higher is narrower)"),
            0.3,
            8.0,
            "",
            2,
            Box::new(move |c| band(c).q),
            Box::new(move |c, v| edit(c, &|b| b.q = v)),
        ));
        out.push(Param::number(
            &format!("Band {n} threshold (relative to whole voice)"),
            -40.0,
            10.0,
            "dB",
            1,
            Box::new(move |c| band(c).threshold_db),
            Box::new(move |c, v| edit(c, &|b| b.threshold_db = v)),
        ));
        out.push(Param::number(&format!("Band {n} ratio"), 1.0, 20.0, "to 1", 1, Box::new(move |c| band(c).ratio), Box::new(move |c, v| edit(c, &|b| b.ratio = v))));
        out.push(Param::number(
            &format!("Band {n} maximum reduction"),
            0.0,
            24.0,
            "dB",
            1,
            Box::new(move |c| band(c).max_reduction_db),
            Box::new(move |c, v| edit(c, &|b| b.max_reduction_db = v)),
        ));
    }
    out
}

fn eq_sections(title: &str, list: fn(&Config) -> &Vec<EqBand>, list_mut: fn(&mut Config) -> &mut Vec<EqBand>, cfg: &Config) -> Vec<Section> {
    (0..list(cfg).len())
        .map(|i| {
            let band = move |c: &Config| list(c).get(i).cloned().unwrap_or_default();
            let edit = move |c: &mut Config, f: &dyn Fn(&mut EqBand)| {
                if let Some(b) = list_mut(c).get_mut(i) {
                    f(b);
                }
            };
            let params = vec![
                Param::choice("Type", EQ_TYPES, Box::new(move |c| kind_index(band(c).kind)), Box::new(move |c, v| edit(c, &|b| b.kind = kind_from(v)))),
                Param::number("Frequency", 20.0, 20000.0, "Hz", 0, Box::new(move |c| band(c).freq), Box::new(move |c, v| edit(c, &|b| b.freq = v))),
                Param::number("Gain", -24.0, 24.0, "dB", 1, Box::new(move |c| band(c).gain_db), Box::new(move |c, v| edit(c, &|b| b.gain_db = v))),
                Param::number("Q (width, higher is narrower)", 0.1, 10.0, "", 2, Box::new(move |c| band(c).q), Box::new(move |c, v| edit(c, &|b| b.q = v))),
            ];
            let defaults = move |c: &mut Config| {
                let d = list(&Config::default()).get(i).cloned().unwrap_or_default();
                edit(c, &|b| *b = d.clone());
            };
            Section::new(&format!("{title} band {}", i + 1), params, Box::new(defaults))
                .toggle(Box::new(move |c| band(c).enabled), Box::new(move |c, on| edit(c, &|b| b.enabled = on)))
        })
        .collect()
}

fn percent(name: &str, get: fn(&Config) -> f32, set: fn(&mut Config, f32)) -> Param {
    Param::number(name, 0.0, 100.0, "percent", 0, Box::new(move |c| get(c) * 100.0), Box::new(move |c, v| set(c, v / 100.0)))
}

const AUTOTUNE_STYLES: &[&str] = &[
    "Custom (your own settings)",
    "Natural (transparent, keeps your vibrato and drift)",
    "Pop (tight and polished)",
    "Hard (instant, robotic effect)",
    "Singing with ornaments (keeps slides and vibrato, for makam and arabesque)",
];
const AUTOTUNE_PRESETS: [(f32, f32, f32, f32, f32, f32); 4] =
    [(60.0, 0.5, 0.0, 1.0, 1.0, 1.0), (20.0, 0.2, 0.0, 0.8, 1.0, 1.0), (0.0, 0.0, 0.0, 0.0, 1.0, 0.0), (90.0, 0.7, 60.0, 1.0, 0.85, 1.0)];
const VOICE_TYPES: &[&str] = &["Automatic (wide range)", "Low voice (bass, baritone)", "Medium voice (tenor, alto)", "High voice (soprano, lowest delay)"];

fn autotune_style(c: &Config) -> f32 {
    let a = &c.fx.autotune;
    AUTOTUNE_PRESETS
        .iter()
        .position(|&(retune, humanize, flex, glide, strength, vibrato)| {
            (a.strength - strength).abs() < 0.005
                && (a.retune_ms - retune).abs() < 0.5
                && (a.humanize - humanize).abs() < 0.005
                && (a.flex_tune_cents - flex).abs() < 0.5
                && (a.glide_keep - glide).abs() < 0.005
                && (a.natural_vibrato - vibrato).abs() < 0.005
        })
        .map_or(0.0, |i| i as f32 + 1.0)
}

fn set_autotune_style(c: &mut Config, v: f32) {
    if let Some(&(retune, humanize, flex, glide, strength, vibrato)) = (v.round() as usize).checked_sub(1).and_then(|i| AUTOTUNE_PRESETS.get(i)) {
        let a = &mut c.fx.autotune;
        a.strength = strength;
        a.glide_keep = glide;
        a.retune_ms = retune;
        a.humanize = humanize;
        a.flex_tune_cents = flex;
        a.natural_vibrato = vibrato;
    }
}

fn note_flag(prefix: &str, i: usize, get: fn(&Config) -> u16, set: fn(&mut Config, u16)) -> Param {
    Param::choice(
        &format!("{prefix}: allow {}", NOTES[i]),
        ON_OFF,
        Box::new(move |c| (get(c) >> i & 1) as f32),
        Box::new(move |c, v| {
            let bit = 1u16 << i;
            let notes = get(c);
            set(c, if v >= 0.5 { notes | bit } else { notes & !bit });
        }),
    )
}

fn autotune_params() -> Vec<Param> {
    let mut out = vec![
        Param::choice(
            "Style (sets correction, retune speed, humanize, flex-tune, natural vibrato and slide protection)",
            AUTOTUNE_STYLES,
            Box::new(autotune_style),
            Box::new(set_autotune_style),
        ),
        Param::choice(
            "Voice type (a higher voice means less delay)",
            VOICE_TYPES,
            Box::new(|c| c.fx.autotune.voice as f32),
            Box::new(|c, v| c.fx.autotune.voice = v.round() as u8),
        ),
        Param::choice(
            "Key (the tonic or karar note of the scale)",
            KEY_NAMES,
            Box::new(|c| c.fx.autotune.key as f32),
            Box::new(|c, v| c.fx.autotune.key = v.round() as u8),
        ),
        Param::choice(
            "Scale (not used when the key is automatic)",
            SCALE_NAMES,
            Box::new(|c| c.fx.autotune.scale as f32),
            Box::new(|c, v| c.fx.autotune.scale = v.round() as u8),
        ),
        num!("Fine tune of the key", -50.0, 50.0, "cents", 0, |c| c.fx.autotune.tonic_cents),
        num!("Retune speed (0 is instant and robotic, higher is more natural)", 0.0, 400.0, "ms", 0, |c| c.fx.autotune.retune_ms),
        percent("Humanize (long notes keep their natural drift)", |c| c.fx.autotune.humanize, |c, v| c.fx.autotune.humanize = v),
        num!("Flex-tune (only notes this close to the target are corrected, 0 corrects every note)", 0.0, 300.0, "cents", 0, |c| c.fx.autotune.flex_tune_cents),
        Param::number(
            "Natural vibrato (100 keeps your vibrato, 0 removes it, 200 doubles it)",
            0.0,
            200.0,
            "percent",
            0,
            Box::new(|c| c.fx.autotune.natural_vibrato * 100.0),
            Box::new(|c, v| c.fx.autotune.natural_vibrato = v / 100.0),
        ),
        percent("Correction amount", |c| c.fx.autotune.strength, |c, v| c.fx.autotune.strength = v),
        percent("Slide protection (leaves slides, glides and ornaments alone)", |c| c.fx.autotune.glide_keep, |c, v| c.fx.autotune.glide_keep = v),
        num!("Added vibrato depth (0 adds none)", 0.0, 100.0, "cents", 0, |c| c.fx.autotune.vibrato_cents),
        num!("Added vibrato speed", 0.5, 10.0, "Hz", 1, |c| c.fx.autotune.vibrato_rate_hz),
        num!("Formant shift (positive sounds smaller, negative sounds bigger)", -6.0, 6.0, "semitones", 1, |c| c.fx.autotune.formant),
        num!("Transpose after correction", -12.0, 12.0, "semitones", 1, |c| c.fx.autotune.transpose),
        num!("Tuning of A (concert pitch)", 400.0, 480.0, "Hz", 1, |c| c.fx.autotune.reference_hz),
    ];
    out.extend((0..12).map(|i| note_flag("Custom scale", i, |c| c.fx.autotune.custom_notes, |c, v| c.fx.autotune.custom_notes = v)));
    out
}

fn note_tune_params() -> Vec<Param> {
    let mut out = vec![
        Param::choice(
            "Voice type (a higher voice means less delay)",
            VOICE_TYPES,
            Box::new(|c| c.fx.note_tune.voice as f32),
            Box::new(|c, v| c.fx.note_tune.voice = v.round() as u8),
        ),
        Param::choice(
            "Key (the tonic or karar note of the scale)",
            KEY_NAMES,
            Box::new(|c| c.fx.note_tune.key as f32),
            Box::new(|c, v| c.fx.note_tune.key = v.round() as u8),
        ),
        Param::choice(
            "Scale (not used when the key is automatic)",
            SCALE_NAMES,
            Box::new(|c| c.fx.note_tune.scale as f32),
            Box::new(|c, v| c.fx.note_tune.scale = v.round() as u8),
        ),
        num!("Fine tune of the key", -50.0, 50.0, "cents", 0, |c| c.fx.note_tune.tonic_cents),
        percent("Pitch center (moves each whole note onto the scale)", |c| c.fx.note_tune.pitch_center, |c, v| c.fx.note_tune.pitch_center = v),
        percent("Pitch drift correction (steadies slow wandering inside a note)", |c| c.fx.note_tune.pitch_drift, |c, v| c.fx.note_tune.pitch_drift = v),
        Param::number(
            "Vibrato (100 keeps your vibrato, 0 removes it, 200 doubles it)",
            0.0,
            200.0,
            "percent",
            0,
            Box::new(|c| c.fx.note_tune.vibrato * 100.0),
            Box::new(|c, v| c.fx.note_tune.vibrato = v / 100.0),
        ),
        num!("Note transition (how smoothly one note glides into the next)", 0.0, 300.0, "ms", 0, |c| c.fx.note_tune.transition_ms),
        num!("Look-ahead (more hears each note better but adds delay)", 40.0, 400.0, "ms", 0, |c| c.fx.note_tune.lookahead_ms),
        num!("Formant shift (positive sounds smaller, negative sounds bigger)", -6.0, 6.0, "semitones", 1, |c| c.fx.note_tune.formant),
        num!("Transpose after correction", -12.0, 12.0, "semitones", 1, |c| c.fx.note_tune.transpose),
        num!("Tuning of A (concert pitch)", 400.0, 480.0, "Hz", 1, |c| c.fx.note_tune.reference_hz),
    ];
    out.extend((0..12).map(|i| note_flag("Custom scale", i, |c| c.fx.note_tune.custom_notes, |c, v| c.fx.note_tune.custom_notes = v)));
    out
}

fn reverb_sections(cfg: &Config) -> Vec<Section> {
    (0..cfg.fx.reverbs.len())
        .map(|i| {
            let get = move |c: &Config| c.fx.reverbs.get(i).cloned().unwrap_or_default();
            let edit = move |c: &mut Config, f: &dyn Fn(&mut ReverbCfg)| {
                if let Some(r) = c.fx.reverbs.get_mut(i) {
                    f(r);
                }
            };
            let params = vec![
                Param::number("Level", 0.0, 100.0, "percent", 0, Box::new(move |c| get(c).mix * 100.0), Box::new(move |c, v| edit(c, &|r| r.mix = v / 100.0))),
                Param::number("Decay time", 0.1, 20.0, "seconds", 1, Box::new(move |c| get(c).decay_s), Box::new(move |c, v| edit(c, &|r| r.decay_s = v))),
                Param::number("Room size", 0.2, 3.0, "times", 2, Box::new(move |c| get(c).size), Box::new(move |c, v| edit(c, &|r| r.size = v))),
                Param::number(
                    "Darkness (lower removes more treble from the tail)",
                    500.0,
                    20000.0,
                    "Hz",
                    0,
                    Box::new(move |c| get(c).damping_hz),
                    Box::new(move |c, v| edit(c, &|r| r.damping_hz = v)),
                ),
                Param::number("Pre-delay", 0.0, 250.0, "ms", 0, Box::new(move |c| get(c).predelay_ms), Box::new(move |c, v| edit(c, &|r| r.predelay_ms = v))),
            ];
            let defaults = move |c: &mut Config| {
                let d = FxCfg::default().reverbs.get(i).cloned().unwrap_or_default();
                edit(c, &|r| *r = d.clone());
            };
            let title = format!("FX reverb: {}", REVERB_PRESETS.get(i).map_or("Custom", |p| p.0));
            Section::new(&title, params, Box::new(defaults)).toggle(Box::new(move |c| get(c).enabled), Box::new(move |c, on| edit(c, &|r| r.enabled = on))).fx()
        })
        .collect()
}

fn fx_sections(cfg: &Config) -> Vec<Section> {
    let mut out = vec![
        toggle!(
            Section::new(
                "FX note correction (Melodyne style, corrects each whole note with look-ahead)",
                note_tune_params(),
                Box::new(|c| c.fx.note_tune = Default::default())
            )
            .fx(),
            |c| c.fx.note_tune.enabled
        ),
        toggle!(Section::new("FX autotune (live pitch correction)", autotune_params(), Box::new(|c| c.fx.autotune = Default::default())).fx(), |c| c.fx.autotune.enabled),
        toggle!(
            Section::new(
                "FX pitch shifter (deeper or higher voice)",
                vec![
                    num!("Shift", -12.0, 12.0, "semitones", 1, |c| c.fx.pitch.semitones),
                    num!("Formant shift (positive sounds smaller, negative sounds bigger)", -6.0, 6.0, "semitones", 1, |c| c.fx.pitch.formant),
                ],
                Box::new(|c| c.fx.pitch = Default::default())
            )
            .fx(),
            |c| c.fx.pitch.enabled
        ),
        toggle!(
            Section::new(
                "FX bass boost",
                vec![
                    num!("Bass level", 0.0, 24.0, "dB", 1, |c| c.fx.bass.level_db),
                    num!("Bass frequency", 30.0, 400.0, "Hz", 0, |c| c.fx.bass.frequency),
                    percent("Harmonics (makes bass audible on small speakers)", |c| c.fx.bass.harmonics, |c, v| c.fx.bass.harmonics = v),
                ],
                Box::new(|c| c.fx.bass = Default::default()),
            )
            .fx(),
            |c| c.fx.bass.enabled
        ),
        toggle!(
            Section::new(
                "FX 8D audio (voice circles around your head, microphone is made mono)",
                vec![
                    num!("Time for one full turn", 1.0, 60.0, "seconds", 1, |c| c.fx.spatial.period_s),
                    Param::choice("Movement", SPIN_DIRECTIONS, Box::new(|c| c.fx.spatial.direction as f32), Box::new(|c, v| c.fx.spatial.direction = v.round() as u8)),
                    percent("Width of the movement", |c| c.fx.spatial.depth, |c, v| c.fx.spatial.depth = v),
                    percent("Front and back effect (voice gets duller behind you)", |c| c.fx.spatial.front_back, |c, v| c.fx.spatial.front_back = v),
                ],
                Box::new(|c| c.fx.spatial = Default::default()),
            )
            .fx(),
            |c| c.fx.spatial.enabled
        ),
        toggle!(
            Section::new(
                "FX robot voice",
                vec![
                    num!("Ring modulator frequency", 10.0, 1000.0, "Hz", 0, |c| c.fx.robot.carrier_hz),
                    percent("Ring modulator depth", |c| c.fx.robot.depth, |c, v| c.fx.robot.depth = v),
                    percent("Metallic ringing", |c| c.fx.robot.metallic, |c, v| c.fx.robot.metallic = v),
                    percent("Mix", |c| c.fx.robot.mix, |c, v| c.fx.robot.mix = v),
                ],
                Box::new(|c| c.fx.robot = Default::default()),
            )
            .fx(),
            |c| c.fx.robot.enabled
        ),
        toggle!(
            Section::new(
                "FX vocoder (your voice plays a synthesizer)",
                vec![
                    Param::choice(
                        "Synthesizer sound",
                        VOCODER_CARRIERS,
                        Box::new(|c| c.fx.vocoder.carrier as f32),
                        Box::new(|c, v| c.fx.vocoder.carrier = v.round() as u8)
                    ),
                    Param::choice("Note", NOTES, Box::new(|c| c.fx.vocoder.key as f32), Box::new(|c, v| c.fx.vocoder.key = v.round() as u8)),
                    num!("Octave", 1.0, 5.0, "", 0, |c| c.fx.vocoder.octave),
                    percent("Clarity (keeps consonants understandable)", |c| c.fx.vocoder.clarity, |c, v| c.fx.vocoder.clarity = v),
                    num!("Level", -24.0, 24.0, "dB", 1, |c| c.fx.vocoder.level_db),
                    percent("Mix", |c| c.fx.vocoder.mix, |c, v| c.fx.vocoder.mix = v),
                ],
                Box::new(|c| c.fx.vocoder = Default::default()),
            )
            .fx(),
            |c| c.fx.vocoder.enabled
        ),
        toggle!(
            Section::new(
                "FX telephone and radio",
                vec![
                    Param::choice("Style", TELEPHONE_STYLES, Box::new(|c| c.fx.telephone.style as f32), Box::new(|c, v| c.fx.telephone.style = v.round() as u8)),
                    percent("Distortion", |c| c.fx.telephone.drive, |c, v| c.fx.telephone.drive = v),
                    percent("Mix", |c| c.fx.telephone.mix, |c, v| c.fx.telephone.mix = v),
                ],
                Box::new(|c| c.fx.telephone = Default::default()),
            )
            .fx(),
            |c| c.fx.telephone.enabled
        ),
        toggle!(
            Section::new(
                "FX chorus (thicker, doubled voice)",
                vec![
                    num!("Speed", 0.05, 8.0, "Hz", 2, |c| c.fx.chorus.rate_hz),
                    num!("Depth", 0.1, 15.0, "ms", 1, |c| c.fx.chorus.depth_ms),
                    percent("Mix", |c| c.fx.chorus.mix, |c, v| c.fx.chorus.mix = v),
                ],
                Box::new(|c| c.fx.chorus = Default::default()),
            )
            .fx(),
            |c| c.fx.chorus.enabled
        ),
        toggle!(
            Section::new(
                "FX echo",
                vec![
                    num!("Time between echoes", 20.0, 2000.0, "ms", 0, |c| c.fx.echo.time_ms),
                    percent("Repeats", |c| c.fx.echo.feedback, |c, v| c.fx.echo.feedback = v),
                    num!("Darkness of repeats (lower is darker)", 500.0, 20000.0, "Hz", 0, |c| c.fx.echo.tone_hz),
                    percent("Level", |c| c.fx.echo.mix, |c, v| c.fx.echo.mix = v),
                    flag!("Bounce between left and right", |c| c.fx.echo.ping_pong),
                ],
                Box::new(|c| c.fx.echo = Default::default()),
            )
            .fx(),
            |c| c.fx.echo.enabled
        ),
        toggle!(
            Section::new(
                "FX flanger (jet sweep)",
                vec![
                    num!("Speed", 0.02, 10.0, "Hz", 2, |c| c.fx.flanger.rate_hz),
                    num!("Depth", 0.1, 8.0, "ms", 1, |c| c.fx.flanger.depth_ms),
                    percent("Feedback", |c| c.fx.flanger.feedback, |c, v| c.fx.flanger.feedback = v),
                    percent("Mix", |c| c.fx.flanger.mix, |c, v| c.fx.flanger.mix = v),
                ],
                Box::new(|c| c.fx.flanger = Default::default()),
            )
            .fx(),
            |c| c.fx.flanger.enabled
        ),
        toggle!(
            Section::new(
                "FX phaser (swirling sweep)",
                vec![
                    num!("Speed", 0.02, 10.0, "Hz", 2, |c| c.fx.phaser.rate_hz),
                    percent("Depth", |c| c.fx.phaser.depth, |c, v| c.fx.phaser.depth = v),
                    percent("Feedback", |c| c.fx.phaser.feedback, |c, v| c.fx.phaser.feedback = v),
                    percent("Mix", |c| c.fx.phaser.mix, |c, v| c.fx.phaser.mix = v),
                ],
                Box::new(|c| c.fx.phaser = Default::default()),
            )
            .fx(),
            |c| c.fx.phaser.enabled
        ),
        toggle!(
            Section::new(
                "FX tremolo (pulsing volume)",
                vec![num!("Speed", 0.1, 30.0, "Hz", 1, |c| c.fx.tremolo.rate_hz), percent("Depth", |c| c.fx.tremolo.depth, |c, v| c.fx.tremolo.depth = v),],
                Box::new(|c| c.fx.tremolo = Default::default()),
            )
            .fx(),
            |c| c.fx.tremolo.enabled
        ),
        toggle!(
            Section::new(
                "FX vibrato (wobbling pitch)",
                vec![num!("Speed", 0.5, 12.0, "Hz", 1, |c| c.fx.vibrato.rate_hz), num!("Depth", 0.0, 100.0, "cents", 0, |c| c.fx.vibrato.depth_cents),],
                Box::new(|c| c.fx.vibrato = Default::default()),
            )
            .fx(),
            |c| c.fx.vibrato.enabled
        ),
        toggle!(
            Section::new(
                "FX overdrive and distortion",
                vec![
                    percent("Drive", |c| c.fx.overdrive.drive, |c, v| c.fx.overdrive.drive = v),
                    num!("Tone (lower is darker)", 800.0, 20000.0, "Hz", 0, |c| c.fx.overdrive.tone_hz),
                    num!("Level", -24.0, 12.0, "dB", 1, |c| c.fx.overdrive.level_db),
                    percent("Mix", |c| c.fx.overdrive.mix, |c, v| c.fx.overdrive.mix = v),
                ],
                Box::new(|c| c.fx.overdrive = Default::default()),
            )
            .fx(),
            |c| c.fx.overdrive.enabled
        ),
        toggle!(
            Section::new(
                "FX bitcrusher (lo-fi, retro game)",
                vec![
                    num!("Bit depth", 1.0, 16.0, "bits", 0, |c| c.fx.bitcrusher.bits),
                    num!("Sample rate", 500.0, 48000.0, "Hz", 0, |c| c.fx.bitcrusher.rate_hz),
                    percent("Mix", |c| c.fx.bitcrusher.mix, |c, v| c.fx.bitcrusher.mix = v),
                ],
                Box::new(|c| c.fx.bitcrusher = Default::default()),
            )
            .fx(),
            |c| c.fx.bitcrusher.enabled
        ),
        toggle!(
            Section::new(
                "FX tape (warm saturation and wobble)",
                vec![
                    percent("Saturation", |c| c.fx.tape.saturation, |c, v| c.fx.tape.saturation = v),
                    percent("Wow and flutter", |c| c.fx.tape.wobble, |c, v| c.fx.tape.wobble = v),
                    num!("Treble loss (lower is darker)", 1500.0, 20000.0, "Hz", 0, |c| c.fx.tape.tone_hz),
                ],
                Box::new(|c| c.fx.tape = Default::default()),
            )
            .fx(),
            |c| c.fx.tape.enabled
        ),
        toggle!(
            Section::new(
                "FX harmonizer (two extra singing voices)",
                vec![
                    num!("First voice", -12.0, 12.0, "semitones", 0, |c| c.fx.harmonizer.first),
                    num!("Second voice (0 turns it off)", -12.0, 12.0, "semitones", 0, |c| c.fx.harmonizer.second),
                    percent("Level of the extra voices", |c| c.fx.harmonizer.level, |c, v| c.fx.harmonizer.level = v),
                ],
                Box::new(|c| c.fx.harmonizer = Default::default()),
            )
            .fx(),
            |c| c.fx.harmonizer.enabled
        ),
        toggle!(
            Section::new(
                "FX octaver (octave below and above)",
                vec![
                    percent("Octave below", |c| c.fx.octaver.down, |c, v| c.fx.octaver.down = v),
                    percent("Octave above", |c| c.fx.octaver.up, |c, v| c.fx.octaver.up = v),
                    percent("Original voice", |c| c.fx.octaver.dry, |c, v| c.fx.octaver.dry = v),
                ],
                Box::new(|c| c.fx.octaver = Default::default()),
            )
            .fx(),
            |c| c.fx.octaver.enabled
        ),
        toggle!(
            Section::new(
                "FX underwater",
                vec![
                    num!("Muffling (lower is deeper)", 200.0, 4000.0, "Hz", 0, |c| c.fx.underwater.muffle_hz),
                    percent("Wobble", |c| c.fx.underwater.wobble, |c, v| c.fx.underwater.wobble = v),
                    percent("Mix", |c| c.fx.underwater.mix, |c, v| c.fx.underwater.mix = v),
                ],
                Box::new(|c| c.fx.underwater = Default::default()),
            )
            .fx(),
            |c| c.fx.underwater.enabled
        ),
        toggle!(
            Section::new(
                "FX trance gate (rhythmic chopping)",
                vec![
                    Param::choice("Pattern", GATE_PATTERNS, Box::new(|c| c.fx.trance_gate.pattern as f32), Box::new(|c, v| c.fx.trance_gate.pattern = v.round() as u8)),
                    num!("Speed (steps per second)", 1.0, 32.0, "Hz", 1, |c| c.fx.trance_gate.rate_hz),
                    percent("Depth", |c| c.fx.trance_gate.depth, |c, v| c.fx.trance_gate.depth = v),
                    percent("Smoothness", |c| c.fx.trance_gate.smooth, |c, v| c.fx.trance_gate.smooth = v),
                ],
                Box::new(|c| c.fx.trance_gate = Default::default()),
            )
            .fx(),
            |c| c.fx.trance_gate.enabled
        ),
        toggle!(
            Section::new(
                "FX auto-wah (the louder you speak, the higher it sweeps)",
                vec![
                    percent("Sensitivity", |c| c.fx.auto_wah.sensitivity, |c, v| c.fx.auto_wah.sensitivity = v),
                    num!("Lowest frequency", 100.0, 2000.0, "Hz", 0, |c| c.fx.auto_wah.low_hz),
                    num!("Highest frequency", 500.0, 12000.0, "Hz", 0, |c| c.fx.auto_wah.high_hz),
                    percent("Resonance", |c| c.fx.auto_wah.resonance, |c, v| c.fx.auto_wah.resonance = v),
                    percent("Mix", |c| c.fx.auto_wah.mix, |c, v| c.fx.auto_wah.mix = v),
                ],
                Box::new(|c| c.fx.auto_wah = Default::default()),
            )
            .fx(),
            |c| c.fx.auto_wah.enabled
        ),
        toggle!(
            Section::new(
                "FX auto-pan (voice moves left and right)",
                vec![num!("Speed", 0.05, 10.0, "Hz", 2, |c| c.fx.auto_pan.rate_hz), percent("Width", |c| c.fx.auto_pan.depth, |c, v| c.fx.auto_pan.depth = v),],
                Box::new(|c| c.fx.auto_pan = Default::default()),
            )
            .fx(),
            |c| c.fx.auto_pan.enabled
        ),
        toggle!(
            Section::new(
                "FX voice doubler (a second take on each side)",
                vec![
                    num!("Delay of the doubles", 8.0, 50.0, "ms", 0, |c| c.fx.doubler.spread_ms),
                    percent("Natural drift", |c| c.fx.doubler.detune, |c, v| c.fx.doubler.detune = v),
                    percent("Level of the doubles", |c| c.fx.doubler.mix, |c, v| c.fx.doubler.mix = v),
                ],
                Box::new(|c| c.fx.doubler = Default::default()),
            )
            .fx(),
            |c| c.fx.doubler.enabled
        ),
        Section::new(
            "FX ducking (reverb and echo get quieter while you speak and bloom in the pauses)",
            vec![percent("Ducking amount", |c| c.fx.duck, |c, v| c.fx.duck = v)],
            Box::new(|c| c.fx.duck = FxCfg::default().duck),
        )
        .fx(),
    ];
    out.extend(reverb_sections(cfg));
    out
}

pub fn limit_to_ranges(cfg: &mut Config) {
    for param in sections(cfg).iter().flat_map(|s| &s.params) {
        let value = (param.get)(cfg);
        let (min, max) = match param.kind {
            Kind::Number { min, max, .. } => (min, max),
            Kind::Choice(options) => (0.0, options.len() as f32 - 1.0),
        };
        let limited = value.clamp(min, max);
        if limited != value {
            (param.set)(cfg, limited);
        }
    }
}

pub fn sections(cfg: &Config) -> Vec<Section> {
    let mut out = vec![
        Section::new(
            "General",
            vec![
                Param::choice("Channels", CHANNELS, Box::new(|c| channel_index(c.channels)), Box::new(|c, v| c.channels = channel_mode(v))).restart(),
                num!("Buffer (higher is safer, lower is less delay)", 10.0, 200.0, "ms", 0, |c| c.buffer_ms).restart(),
                num!("Opus recording bitrate (the next recording uses it)", MIN_KBPS, MAX_KBPS, "kbps", 0, |c| c.recording.bitrate_kbps),
                num!("Input gain", -24.0, 24.0, "dB", 1, |c| c.input_gain_db),
                num!("Output gain", -24.0, 24.0, "dB", 1, |c| c.output_gain_db),
                switch(
                    "Noise reduction (background noise, hum and room echo)",
                    |c| c.noise_reduction.enabled,
                    |c, on| {
                        c.noise_reduction.enabled = on;
                        if !on {
                            c.noise_suppression.enabled = false;
                        }
                    },
                ),
                switch("Noise gate", |c| c.gate.enabled, |c, on| c.gate.enabled = on),
                switch("Breath and mouth noise reducer", |c| c.breath.enabled, |c, on| c.breath.enabled = on),
                switch("Background noise guard", |c| c.noise_guard.enabled, |c, on| c.noise_guard.enabled = on),
                switch("Pop filter", |c| c.pop_filter.enabled, |c, on| c.pop_filter.enabled = on),
                switch("Leveler", |c| c.leveler.enabled, |c, on| c.leveler.enabled = on),
                switch("Auto tone balance", |c| c.auto_tone.enabled, |c, on| c.auto_tone.enabled = on),
                switch("Smart mix (adapts to your voice and microphone)", |c| c.smart_mix.enabled, |c, on| c.smart_mix.enabled = on),
                switch("Resonance suppressor (finds and cuts dirty frequencies)", |c| c.resonance.enabled, |c, on| c.resonance.enabled = on),
                switch("De-esser", |c| c.de_esser.enabled, |c, on| c.de_esser.enabled = on),
                switch("Auto master (loudness and tone)", |c| c.auto_master.enabled, |c, on| c.auto_master.enabled = on),
                switch("Clipper", |c| c.clipper.enabled, |c, on| c.clipper.enabled = on),
            ],
            Box::new(|c| {
                let d = Config::default();
                c.channels = d.channels;
                c.buffer_ms = d.buffer_ms;
                c.recording = d.recording;
                c.input_gain_db = d.input_gain_db;
                c.output_gain_db = d.output_gain_db;
                c.noise_suppression.enabled = d.noise_suppression.enabled;
                c.noise_reduction.enabled = d.noise_reduction.enabled;
                c.gate.enabled = d.gate.enabled;
                c.breath.enabled = d.breath.enabled;
                c.noise_guard.enabled = d.noise_guard.enabled;
                c.pop_filter.enabled = d.pop_filter.enabled;
                c.leveler.enabled = d.leveler.enabled;
                c.auto_tone.enabled = d.auto_tone.enabled;
                c.smart_mix.enabled = d.smart_mix.enabled;
                c.resonance.enabled = d.resonance.enabled;
                c.de_esser.enabled = d.de_esser.enabled;
                c.auto_master.enabled = d.auto_master.enabled;
                c.clipper.enabled = d.clipper.enabled;
            }),
        ),
        toggle!(
            Section::new("Low cut filter", vec![num!("Cutoff frequency", 20.0, 300.0, "Hz", 0, |c| c.high_pass.freq)], Box::new(|c| c.high_pass = Default::default()),),
            |c| c.high_pass.enabled
        ),
        toggle!(
            Section::new(
                "AI noise suppression (extra help for loud changing noise such as typing, traffic or fans)",
                vec![],
                Box::new(|c| c.noise_suppression = Default::default())
            ),
            |c| c.noise_suppression.enabled
        ),
        toggle!(
            Section::new(
                "Noise reduction (background noise, hum and room echo)",
                vec![
                    num!("Background noise reduction (most it takes away)", 0.0, 40.0, "dB", 1, |c| c.noise_reduction.noise_reduction_db),
                    Param::number(
                        "Room echo reduction (the echo time is measured automatically)",
                        0.0,
                        100.0,
                        "percent",
                        0,
                        Box::new(|c| c.noise_reduction.reverb_reduction * 100.0),
                        Box::new(|c, v| c.noise_reduction.reverb_reduction = v / 100.0)
                    ),
                    flag!("Automatic hum removal (50 or 60 Hz)", |c| c.noise_reduction.hum_removal),
                ],
                Box::new(|c| c.noise_reduction = Default::default()),
            ),
            |c| c.noise_reduction.enabled
        ),
        toggle!(
            Section::new(
                "Pop filter (plosive P and B reducer)",
                vec![
                    num!("Pop frequency limit", 60.0, 400.0, "Hz", 0, |c| c.pop_filter.frequency),
                    num!("Sensitivity (lower catches more pops)", 0.0, 24.0, "dB", 1, |c| c.pop_filter.sensitivity_db),
                    num!("Maximum reduction", 0.0, 40.0, "dB", 1, |c| c.pop_filter.max_reduction_db),
                ],
                Box::new(|c| c.pop_filter = Default::default()),
            ),
            |c| c.pop_filter.enabled
        ),
        toggle!(
            Section::new(
                "Background noise guard (keeps hiss, rumble and room sound from being boosted, in 5 bands)",
                vec![
                    num!("Works on sound up to this far above the mic noise", 0.0, 30.0, "dB", 1, |c| c.noise_guard.margin_db),
                    num!("Maximum reduction", 0.0, 40.0, "dB", 1, |c| c.noise_guard.max_reduction_db),
                ],
                Box::new(|c| c.noise_guard = Default::default()),
            ),
            |c| c.noise_guard.enabled
        ),
        toggle!(
            Section::new(
                "Noise gate",
                vec![
                    num!("Threshold", -90.0, 0.0, "dB", 1, |c| c.gate.threshold_db),
                    num!("Hysteresis", 0.0, 20.0, "dB", 1, |c| c.gate.hysteresis_db),
                    num!("Closed attenuation (minus 90 mutes fully)", -90.0, 0.0, "dB", 1, |c| c.gate.range_db),
                    num!("Attack", 0.1, 50.0, "ms", 1, |c| c.gate.attack_ms),
                    num!("Hold after you stop talking", 0.0, 2000.0, "ms", 0, |c| c.gate.hold_ms),
                    num!("Release", 5.0, 2000.0, "ms", 0, |c| c.gate.release_ms),
                    flag!("Use voice detection", |c| c.gate.use_voice_detection),
                    num!(
                        "Voice focus: turn down sounds this much quieter than your voice, such as distant talkers and headphone leak (0 turns off)",
                        0.0,
                        60.0,
                        "dB",
                        1,
                        |c| c.gate.ignore_quieter_db
                    ),
                ],
                Box::new(|c| c.gate = Default::default()),
            ),
            |c| c.gate.enabled
        ),
        toggle!(
            Section::new(
                "Breath and mouth noise reducer",
                vec![
                    num!("Reduction", 0.0, 60.0, "dB", 1, |c| c.breath.reduction_db),
                    Param::number(
                        "Speed after speech ends",
                        0.0,
                        100.0,
                        "percent",
                        0,
                        Box::new(|c| c.breath.sensitivity * 100.0),
                        Box::new(|c, v| c.breath.sensitivity = v / 100.0)
                    ),
                ],
                Box::new(|c| c.breath = Default::default()),
            ),
            |c| c.breath.enabled
        ),
        toggle!(
            Section::new(
                "Leveler (automatic volume)",
                vec![
                    num!("Target level", -40.0, -6.0, "dB", 1, |c| c.leveler.target_db),
                    num!("Maximum boost", 0.0, 30.0, "dB", 1, |c| c.leveler.max_boost_db),
                    num!("Maximum cut", 0.0, 30.0, "dB", 1, |c| c.leveler.max_cut_db),
                    num!("Speed", 100.0, 10000.0, "ms", 0, |c| c.leveler.speed_ms),
                ],
                Box::new(|c| c.leveler = Default::default()),
            ),
            |c| c.leveler.enabled
        ),
    ];
    out.push(toggle!(
        Section::new(
            "Auto tone balance (detects dark or bright sound)",
            vec![
                Param::number("Strength", 0.0, 100.0, "percent", 0, Box::new(|c| c.auto_tone.strength * 100.0), Box::new(|c, v| c.auto_tone.strength = v / 100.0)),
                num!("Maximum correction", 0.0, 12.0, "dB", 1, |c| c.auto_tone.max_correction_db),
                num!("Measuring time", 300.0, 10000.0, "ms", 0, |c| c.auto_tone.speed_ms),
                num!("Bass preference", -6.0, 6.0, "dB", 1, |c| c.auto_tone.bass_db),
                num!("Warmth preference", -6.0, 6.0, "dB", 1, |c| c.auto_tone.warmth_db),
                num!("Presence preference", -6.0, 6.0, "dB", 1, |c| c.auto_tone.presence_db),
                num!("Air preference", -6.0, 6.0, "dB", 1, |c| c.auto_tone.air_db),
            ],
            Box::new(|c| c.auto_tone = Default::default()),
        ),
        |c| c.auto_tone.enabled
    ));
    out.extend(eq_sections("Corrective EQ", |c| &c.eq_corrective, |c| &mut c.eq_corrective, cfg));
    out.push(toggle!(
        Section::new(
            "Smart mix (adapts to your voice pitch and microphone type)",
            vec![
                percent("Strength", |c| c.smart_mix.strength, |c, v| c.smart_mix.strength = v),
                Param::choice("Microphone type", MIC_CHOICES, Box::new(|c| c.smart_mix.mic_type as f32), Box::new(|c, v| c.smart_mix.mic_type = v.round() as u8)),
                flag!("Adapt to voice pitch (low, medium or high voice)", |c| c.smart_mix.follow_register),
                flag!("Adapt to microphone type", |c| c.smart_mix.follow_mic),
            ],
            Box::new(|c| c.smart_mix = Default::default()),
        ),
        |c| c.smart_mix.enabled
    ));
    out.push(toggle!(
        Section::new(
            "Resonance suppressor (learns and cuts dirty frequencies, adds 20 ms delay)",
            vec![
                num!("Sensitivity (how far a peak must stand out before it is cut)", 0.0, 15.0, "dB", 1, |c| c.resonance.sensitivity_db),
                percent("Strength", |c| c.resonance.depth, |c, v| c.resonance.depth = v),
                num!("Maximum cut", 0.0, 18.0, "dB", 1, |c| c.resonance.max_reduction_db),
                num!("Lowest frequency to look at", 60.0, 4000.0, "Hz", 0, |c| c.resonance.low_hz),
                num!("Highest frequency to look at", 1000.0, 20000.0, "Hz", 0, |c| c.resonance.high_hz),
            ],
            Box::new(|c| c.resonance = Default::default()),
        ),
        |c| c.resonance.enabled
    ));
    out.push(toggle!(Section::new("Dynamic EQ (boom, mud and harshness control)", dynamic_eq_params(cfg), Box::new(|c| c.dynamic_eq = Default::default())), |c| c
        .dynamic_eq
        .enabled));
    out.push(toggle!(
        Section::new("Peak compressor (fast)", compressor_params("", |c| &c.compressor, |c| &mut c.compressor), Box::new(|c| c.compressor = Default::default())),
        |c| c.compressor.enabled
    ));
    out.push(toggle!(
        Section::new(
            "Opto compressor (smooth, parallel)",
            vec![
                num!("Threshold", -60.0, 0.0, "dB", 1, |c| c.opto.threshold_db),
                num!("Ratio", 1.0, 20.0, "to 1", 1, |c| c.opto.ratio),
                num!("Attack", 0.1, 200.0, "ms", 1, |c| c.opto.attack_ms),
                num!("Release", 5.0, 2000.0, "ms", 0, |c| c.opto.release_ms),
                Param::number("Parallel mix (compressed share)", 0.0, 100.0, "percent", 0, Box::new(|c| c.opto.mix * 100.0), Box::new(|c, v| c.opto.mix = v / 100.0)),
                num!("Makeup gain", 0.0, 24.0, "dB", 1, |c| c.opto.makeup_db),
            ],
            Box::new(|c| c.opto = Default::default()),
        ),
        |c| c.opto.enabled
    ));
    out.extend(eq_sections("Tone EQ", |c| &c.eq_tone, |c| &mut c.eq_tone, cfg));
    let mut mb = vec![
        num!("Low and mid crossover", 60.0, 1000.0, "Hz", 0, |c| c.multiband.low_crossover),
        num!("Mid and high crossover", 1000.0, 12000.0, "Hz", 0, |c| c.multiband.high_crossover),
    ];
    mb.extend(compressor_params("Low band", |c| &c.multiband.low, |c| &mut c.multiband.low));
    mb.extend(compressor_params("Mid band", |c| &c.multiband.mid, |c| &mut c.multiband.mid));
    mb.extend(compressor_params("High band", |c| &c.multiband.high, |c| &mut c.multiband.high));
    out.push(toggle!(Section::new("Multiband compressor", mb, Box::new(|c| c.multiband = Default::default())), |c| c.multiband.enabled));
    out.push(toggle!(
        Section::new(
            "Exciter (clarity and air)",
            vec![
                num!("Frequency", 1000.0, 12000.0, "Hz", 0, |c| c.exciter.frequency),
                num!("Drive", 0.5, 20.0, "", 1, |c| c.exciter.drive),
                Param::number("Mix", 0.0, 100.0, "percent", 0, Box::new(|c| c.exciter.mix * 100.0), Box::new(|c, v| c.exciter.mix = v / 100.0)),
            ],
            Box::new(|c| c.exciter = Default::default()),
        ),
        |c| c.exciter.enabled
    ));
    out.push(toggle!(
        Section::new(
            "Saturation (warmth)",
            vec![
                num!("Drive", 0.1, 10.0, "", 1, |c| c.saturation.drive),
                Param::number("Mix", 0.0, 100.0, "percent", 0, Box::new(|c| c.saturation.mix * 100.0), Box::new(|c, v| c.saturation.mix = v / 100.0)),
            ],
            Box::new(|c| c.saturation = Default::default()),
        ),
        |c| c.saturation.enabled
    ));
    out.push(toggle!(
        Section::new(
            "De-esser (tames harsh S and T sounds)",
            vec![
                flag!("Follow the pitch of your voice automatically", |c| c.de_esser.follow_voice),
                num!("Frequency (used when not following)", 3000.0, 12000.0, "Hz", 0, |c| c.de_esser.frequency),
                num!("Threshold (higher catches only the harshest sounds)", -30.0, 0.0, "dB", 1, |c| c.de_esser.threshold_db),
                num!("Maximum reduction", 0.0, 24.0, "dB", 1, |c| c.de_esser.max_reduction_db),
            ],
            Box::new(|c| c.de_esser = Default::default()),
        ),
        |c| c.de_esser.enabled
    ));
    out.extend(eq_sections("Mastering EQ", |c| &c.eq_master, |c| &mut c.eq_master, cfg));
    let mut master = vec![
        num!("Low and low-mid crossover", 40.0, 500.0, "Hz", 0, |c| c.master_multiband.crossover_low),
        num!("Low-mid and high-mid crossover", 300.0, 4000.0, "Hz", 0, |c| c.master_multiband.crossover_mid),
        num!("High-mid and high crossover", 2000.0, 16000.0, "Hz", 0, |c| c.master_multiband.crossover_high),
    ];
    master.extend(compressor_params("Low band", |c| &c.master_multiband.low, |c| &mut c.master_multiband.low));
    master.extend(compressor_params("Low-mid band", |c| &c.master_multiband.low_mid, |c| &mut c.master_multiband.low_mid));
    master.extend(compressor_params("High-mid band", |c| &c.master_multiband.high_mid, |c| &mut c.master_multiband.high_mid));
    master.extend(compressor_params("High band", |c| &c.master_multiband.high, |c| &mut c.master_multiband.high));
    out.push(toggle!(Section::new("Mastering multiband compressor (4 bands)", master, Box::new(|c| c.master_multiband = Default::default())), |c| c
        .master_multiband
        .enabled));
    out.push(toggle!(
        Section::new(
            "Auto master (keeps loudness steady and follows your voice pitch)",
            vec![
                num!("Target voice level", -40.0, -6.0, "dB", 1, |c| c.auto_master.target_db),
                num!("Maximum change", 0.0, 18.0, "dB", 1, |c| c.auto_master.max_gain_db),
                num!("Speed", 200.0, 20000.0, "ms", 0, |c| c.auto_master.speed_ms),
                percent("Tone follows voice pitch", |c| c.auto_master.tone_follow, |c, v| c.auto_master.tone_follow = v),
            ],
            Box::new(|c| c.auto_master = Default::default()),
        ),
        |c| c.auto_master.enabled
    ));
    out.push(toggle!(
        Section::new(
            "Clipper (shaves stray peaks after the effects, before the limiter)",
            vec![
                num!("Ceiling", -12.0, 0.0, "dB", 1, |c| c.clipper.ceiling_db),
                percent("Softness (higher starts rounding peaks earlier)", |c| c.clipper.softness, |c, v| c.clipper.softness = v),
            ],
            Box::new(|c| c.clipper = Default::default()),
        ),
        |c| c.clipper.enabled
    ));
    out.push(toggle!(
        Section::new(
            "Limiter (last stage, after the creative effects)",
            vec![
                num!("Ceiling", -12.0, 0.0, "dB", 1, |c| c.limiter.ceiling_db),
                num!("Lookahead", 0.5, 10.0, "ms", 1, |c| c.limiter.lookahead_ms),
                num!("Release", 5.0, 1000.0, "ms", 0, |c| c.limiter.release_ms),
                flag!("True peak detection", |c| c.limiter.true_peak),
            ],
            Box::new(|c| c.limiter = Default::default()),
        ),
        |c| c.limiter.enabled
    ));
    out.extend(fx_sections(cfg));
    out
}
