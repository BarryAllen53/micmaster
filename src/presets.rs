use crate::config::Config;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

pub const DEFAULT_PRESET: &str = "Studio voice";
const MAX_NAME_LEN: usize = 40;

type Shape = fn(&mut Config);

const BUILTIN: &[(&str, Shape)] = &[
    (DEFAULT_PRESET, studio),
    ("Natural voice (light processing)", natural),
    ("Broadcast voice (radio style)", broadcast),
    ("Headset for games and chat", headset),
    ("Noisy room", noisy_room),
    ("Clean (noise removal only)", clean),
];

pub struct Preset {
    pub name: String,
    pub builtin: bool,
}

fn studio(_: &mut Config) {}

fn natural(c: &mut Config) {
    c.compressor.threshold_db = -16.0;
    c.compressor.ratio = 2.5;
    c.compressor.attack_ms = 10.0;
    c.opto.enabled = false;
    c.exciter.enabled = false;
    c.saturation.enabled = false;
    c.multiband.enabled = false;
    c.master_multiband.enabled = false;
    c.auto_tone.strength = 0.4;
    c.smart_mix.strength = 0.5;
    c.resonance.depth = 0.4;
    c.de_esser.max_reduction_db = 5.0;
    c.auto_master.max_gain_db = 3.0;
    for b in c.eq_tone.iter_mut().take(3) {
        b.gain_db *= 0.5;
    }
}

fn broadcast(c: &mut Config) {
    c.compressor.threshold_db = -18.0;
    c.compressor.ratio = 5.0;
    c.compressor.makeup_db = 3.0;
    c.opto.ratio = 4.0;
    c.opto.mix = 0.9;
    c.exciter.mix = 0.2;
    c.saturation.mix = 0.25;
    c.de_esser.max_reduction_db = 12.0;
    c.auto_master.target_db = -17.0;
    let gains = [2.5, 3.0, 2.5];
    for (b, g) in c.eq_tone.iter_mut().zip(gains) {
        b.gain_db = g;
    }
}

fn headset(c: &mut Config) {
    c.high_pass.freq = 110.0;
    c.pop_filter.sensitivity_db = 5.0;
    c.pop_filter.max_reduction_db = 24.0;
    c.gate.ignore_quieter_db = 15.0;
    c.noise_guard.max_reduction_db = 20.0;
    c.exciter.mix = 0.08;
    c.smart_mix.mic_type = 1;
}

fn noisy_room(c: &mut Config) {
    c.high_pass.freq = 120.0;
    c.noise_suppression.enabled = true;
    c.noise_reduction.noise_reduction_db = 25.0;
    c.noise_reduction.reverb_reduction = 0.8;
    c.gate.threshold_db = -45.0;
    c.gate.ignore_quieter_db = 14.0;
    c.breath.reduction_db = 40.0;
    c.noise_guard.margin_db = 14.0;
    c.noise_guard.max_reduction_db = 25.0;
    c.leveler.max_boost_db = 10.0;
    c.auto_master.max_gain_db = 4.0;
    c.exciter.enabled = false;
}

fn clean(c: &mut Config) {
    c.noise_suppression.enabled = true;
    c.leveler.enabled = false;
    c.auto_tone.enabled = false;
    c.dynamic_eq.enabled = false;
    c.compressor.enabled = false;
    c.opto.enabled = false;
    c.multiband.enabled = false;
    c.exciter.enabled = false;
    c.saturation.enabled = false;
    c.master_multiband.enabled = false;
    c.smart_mix.enabled = false;
    c.resonance.enabled = false;
    c.de_esser.enabled = false;
    c.auto_master.enabled = false;
    c.clipper.enabled = false;
    for b in c.eq_corrective.iter_mut().chain(c.eq_tone.iter_mut()).chain(c.eq_master.iter_mut()) {
        b.enabled = false;
    }
}

pub fn folder(config_path: &Path) -> PathBuf {
    config_path.parent().unwrap_or(Path::new(".")).join("presets")
}

fn builtin(name: &str) -> Option<Shape> {
    BUILTIN.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, f)| *f)
}

fn file_for(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.json"))
}

pub fn list(dir: &Path) -> Vec<Preset> {
    let mut saved: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            (path.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))).then(|| path.file_stem().map(|s| s.to_string_lossy().into_owned())).flatten()
        })
        .filter(|n| builtin(n).is_none())
        .collect();
    saved.sort_by_key(|n| n.to_lowercase());
    BUILTIN.iter().map(|(n, _)| Preset { name: n.to_string(), builtin: true }).chain(saved.into_iter().map(|name| Preset { name, builtin: false })).collect()
}

fn keep_personal(from: &Config, into: &mut Config) {
    into.input_device = from.input_device.clone();
    into.output_device = from.output_device.clone();
    into.channels = from.channels;
    into.buffer_ms = from.buffer_ms;
    into.recording = from.recording.clone();
    into.input_gain_db = from.input_gain_db;
    into.output_gain_db = from.output_gain_db;
}

pub fn load(dir: &Path, name: &str, current: &Config) -> Result<Config> {
    let mut next = match builtin(name) {
        Some(shape) => {
            let mut c = Config::default();
            shape(&mut c);
            c
        }
        None => {
            let path = file_for(dir, name);
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading preset {}", path.display()))?;
            let mut stored: Config = serde_json::from_str(&text).with_context(|| format!("preset {name} is damaged"))?;
            stored.fx.normalize();
            stored
        }
    };
    keep_personal(current, &mut next);
    next.preset = builtin_name(name).unwrap_or(name).to_string();
    Ok(next)
}

fn builtin_name(name: &str) -> Option<&'static str> {
    BUILTIN.iter().map(|(n, _)| *n).find(|n| n.eq_ignore_ascii_case(name))
}

pub fn clean_name(raw: &str) -> Result<String> {
    let name: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        bail!("Type a name for the preset first.");
    }
    if name.chars().count() > MAX_NAME_LEN {
        bail!("Preset names can be at most {MAX_NAME_LEN} characters long.");
    }
    if let Some(bad) = name.chars().find(|c| !(c.is_alphanumeric() || " -_().,'&+".contains(*c))) {
        bail!("Preset names cannot contain the character \"{bad}\".");
    }
    if builtin(&name).is_some() {
        bail!("\"{name}\" is a built-in preset. Choose another name.");
    }
    Ok(name)
}

pub fn save(dir: &Path, raw_name: &str, cfg: &Config) -> Result<String> {
    let name = clean_name(raw_name)?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut stored = cfg.clone();
    stored.input_device = None;
    stored.output_device = None;
    stored.preset = name.clone();
    let text = serde_json::to_string_pretty(&stored)?;
    let path = file_for(dir, &name);
    std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    Ok(name)
}

pub fn delete(dir: &Path, name: &str) -> Result<()> {
    if builtin(name).is_some() {
        bail!("Built-in presets cannot be deleted.");
    }
    let path = file_for(dir, name);
    std::fs::remove_file(&path).with_context(|| format!("deleting {}", path.display()))
}
