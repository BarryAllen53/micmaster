use super::psola::Shifter;
use super::Delay;
use crate::config::{BitcrusherCfg, HarmonizerCfg, OctaverCfg, OverdriveCfg, TapeCfg};
use crate::dsp::db_to_lin;
use crate::dsp::filters::Biquad;
use std::f32::consts::TAU;

const SILENT_LEVEL: f32 = 0.001;

pub struct Overdrive {
    gain: f32,
    tone: [Biquad; 2],
    level: f32,
    mix: f32,
}

impl Overdrive {
    pub fn new(fs: f32, c: &OverdriveCfg) -> Self {
        let tone = Biquad::lowpass(fs, c.tone_hz.clamp(800.0, fs * 0.45), 0.707);
        Self { gain: 1.0 + 60.0 * c.drive.clamp(0.0, 1.0), tone: [tone; 2], level: db_to_lin(c.level_db.clamp(-24.0, 12.0)) * 0.5, mix: c.mix.clamp(0.0, 1.0) }
    }

    pub fn adopt(&mut self, old: &Overdrive) {
        for (t, o) in self.tone.iter_mut().zip(old.tone.iter()) {
            *t = o.retuned(t);
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let hard = (x * self.gain).tanh();
        let first = self.tone[0].process(hard);
        let shaped = self.tone[1].process(first) * self.level * 2.0;
        x + (shaped - x) * self.mix
    }
}

pub struct Bitcrusher {
    levels: f32,
    step: f32,
    phase: f32,
    held: f32,
    mix: f32,
}

impl Bitcrusher {
    pub fn new(fs: f32, c: &BitcrusherCfg) -> Self {
        Self { levels: (c.bits.clamp(1.0, 16.0) - 1.0).exp2(), step: (c.rate_hz.clamp(500.0, fs) / fs).min(1.0), phase: 1.0, held: 0.0, mix: c.mix.clamp(0.0, 1.0) }
    }

    pub fn adopt(&mut self, old: &Bitcrusher) {
        self.phase = old.phase;
        self.held = old.held;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.held = (x.clamp(-1.0, 1.0) * self.levels).round() / self.levels;
        }
        x + (self.held - x) * self.mix
    }
}

pub struct Tape {
    line: Delay,
    wow_phase: f32,
    flutter_phase: f32,
    wow_inc: f32,
    flutter_inc: f32,
    wow: f32,
    flutter: f32,
    drive: f32,
    bump: Biquad,
    roll: [Biquad; 2],
}

impl Tape {
    pub fn new(fs: f32, c: &TapeCfg) -> Self {
        let wobble = c.wobble.clamp(0.0, 1.0);
        let wow = 0.0009 * fs * wobble;
        let flutter = 0.00008 * fs * wobble;
        let saturation = c.saturation.clamp(0.0, 1.0);
        let roll = Biquad::lowpass(fs, c.tone_hz.clamp(1500.0, fs * 0.45), 0.707);
        Self {
            line: Delay::new((2.0 * (wow + flutter)) as usize + 12),
            wow_phase: 0.0,
            flutter_phase: 0.25,
            wow_inc: 0.6 / fs,
            flutter_inc: 8.3 / fs,
            wow,
            flutter,
            drive: 1.0 + 4.0 * saturation,
            bump: Biquad::low_shelf(fs, 100.0, 0.7, 1.0 + 3.0 * saturation),
            roll: [roll; 2],
        }
    }

    pub fn adopt(&mut self, old: &Tape) {
        self.line.adopt(&old.line);
        self.wow_phase = old.wow_phase;
        self.flutter_phase = old.flutter_phase;
        self.bump = old.bump.retuned(&self.bump);
        for (r, o) in self.roll.iter_mut().zip(old.roll.iter()) {
            *r = o.retuned(r);
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.wow_phase = (self.wow_phase + self.wow_inc).fract();
        self.flutter_phase = (self.flutter_phase + self.flutter_inc).fract();
        let squashed = (self.bump.process(x) * self.drive).tanh() / self.drive;
        self.line.push(squashed);
        let d = self.wow + self.flutter + 3.0 + self.wow * (TAU * self.wow_phase).sin() + self.flutter * (TAU * self.flutter_phase).sin();
        let wobbled = self.line.tap_frac(d);
        let first = self.roll[0].process(wobbled);
        self.roll[1].process(first)
    }
}

struct Voice {
    shifter: Shifter,
    gain: f32,
}

fn voices(fs: f32, list: &[(f32, f32)]) -> Vec<Voice> {
    list.iter()
        .filter(|(semitones, gain)| semitones.abs() > 0.01 && *gain > SILENT_LEVEL)
        .map(|&(semitones, gain)| Voice { shifter: Shifter::voice(fs, semitones, 0.0), gain })
        .collect()
}

fn delay_for(voices: &[Voice]) -> (Delay, usize) {
    let lag = voices.first().map_or(1, |v| v.shifter.latency()).max(1);
    (Delay::new(lag + 2), lag)
}

fn adopt_voices(into: &mut [Voice], from: &[Voice]) {
    for (v, o) in into.iter_mut().zip(from.iter()) {
        v.shifter.adopt(&o.shifter);
    }
}

pub struct Harmonizer {
    voices: Vec<Voice>,
    dry: Delay,
    lag: usize,
}

impl Harmonizer {
    pub fn new(fs: f32, c: &HarmonizerCfg) -> Self {
        let level = c.level.clamp(0.0, 1.0);
        let voices = voices(fs, &[(c.first.clamp(-12.0, 12.0), level), (c.second.clamp(-12.0, 12.0), level)]);
        let (dry, lag) = delay_for(&voices);
        Self { voices, dry, lag }
    }

    pub fn adopt(&mut self, old: &Harmonizer) {
        adopt_voices(&mut self.voices, &old.voices);
        self.dry.adopt(&old.dry);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.dry.push(x);
        let mut y = self.dry.tap(self.lag);
        for v in &mut self.voices {
            y += v.shifter.process(x) * v.gain * 0.7;
        }
        y
    }
}

pub struct Octaver {
    voices: Vec<Voice>,
    dry: Delay,
    lag: usize,
    dry_gain: f32,
}

impl Octaver {
    pub fn new(fs: f32, c: &OctaverCfg) -> Self {
        let voices = voices(fs, &[(-12.0, c.down.clamp(0.0, 1.0)), (12.0, c.up.clamp(0.0, 1.0))]);
        let (dry, lag) = delay_for(&voices);
        Self { voices, dry, lag, dry_gain: c.dry.clamp(0.0, 1.0) }
    }

    pub fn adopt(&mut self, old: &Octaver) {
        adopt_voices(&mut self.voices, &old.voices);
        self.dry.adopt(&old.dry);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.dry.push(x);
        let mut y = self.dry.tap(self.lag) * self.dry_gain;
        for v in &mut self.voices {
            y += v.shifter.process(x) * v.gain;
        }
        y
    }
}
