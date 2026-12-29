mod color;
mod detect;
mod gritty;
mod modfx;
mod reverb;
mod scale;
mod spatial;
mod tune;
mod vocoder;

use super::dynamics::Compressor;
use super::time_coef;
use crate::config::{CompressorCfg, FxCfg};
use color::{Bass, Chorus, Echo, Robot, Telephone};
use gritty::{Bitcrusher, Harmonizer, Octaver, Overdrive, Tape};
use modfx::{AutoPan, AutoWah, Doubler, Flanger, Phaser, TranceGate, Tremolo, Underwater, Vibrato};
use reverb::Reverb;
use spatial::Spatial;
use std::any::Any;
use tune::Shifter;
use vocoder::Vocoder;

pub use scale::{KEY_NAMES, SCALE_NAMES};

const SOFT_KNEE: f32 = 0.9;
const DUCK_ATTACK_MS: f32 = 4.0;
const DUCK_RELEASE_MS: f32 = 180.0;
const DUCK_FULL_LEVEL: f32 = 0.1;
const GLUE_LEVEL_MS: f32 = 15.0;
const GLUE: CompressorCfg = CompressorCfg { enabled: true, threshold_db: -13.0, ratio: 4.0, knee_db: 6.0, attack_ms: 5.0, release_ms: 160.0, makeup_db: 0.0 };

pub trait Mono: Send {
    fn run(&mut self, x: f32) -> f32;
    fn adopt_any(&mut self, old: &dyn Any);
    fn as_any(&self) -> &dyn Any;
}

pub trait Wide: Send {
    fn run(&mut self, l: f32, r: f32) -> (f32, f32);
    fn adopt_any(&mut self, old: &dyn Any);
    fn as_any(&self) -> &dyn Any;
}

macro_rules! mono_fx {
    ($($t:ty),*) => {$(
        impl Mono for $t {
            fn run(&mut self, x: f32) -> f32 {
                self.process(x)
            }

            fn adopt_any(&mut self, old: &dyn Any) {
                if let Some(o) = old.downcast_ref::<$t>() {
                    self.adopt(o);
                }
            }

            fn as_any(&self) -> &dyn Any {
                self
            }
        }
    )*};
}

macro_rules! wide_fx {
    ($($t:ty),*) => {$(
        impl Wide for $t {
            fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
                self.process(l, r)
            }

            fn adopt_any(&mut self, old: &dyn Any) {
                if let Some(o) = old.downcast_ref::<$t>() {
                    self.adopt(o);
                }
            }

            fn as_any(&self) -> &dyn Any {
                self
            }
        }
    )*};
}

mono_fx!(Flanger, Phaser, Tremolo, Vibrato, AutoWah, TranceGate, Underwater, Overdrive, Bitcrusher, Tape, Harmonizer, Octaver);
wide_fx!(AutoPan, Doubler);

type Extras = Vec<(u8, Box<dyn Mono>)>;
type Wides = Vec<(u8, Box<dyn Wide>)>;

fn extras(cfg: &FxCfg, fs: f32) -> Extras {
    let mut list: Extras = Vec::new();
    if cfg.harmonizer.enabled {
        list.push((0, Box::new(Harmonizer::new(fs, &cfg.harmonizer))));
    }
    if cfg.octaver.enabled {
        list.push((1, Box::new(Octaver::new(fs, &cfg.octaver))));
    }
    if cfg.overdrive.enabled {
        list.push((2, Box::new(Overdrive::new(fs, &cfg.overdrive))));
    }
    if cfg.bitcrusher.enabled {
        list.push((3, Box::new(Bitcrusher::new(fs, &cfg.bitcrusher))));
    }
    if cfg.tape.enabled {
        list.push((4, Box::new(Tape::new(fs, &cfg.tape))));
    }
    if cfg.underwater.enabled {
        list.push((5, Box::new(Underwater::new(fs, &cfg.underwater))));
    }
    if cfg.vibrato.enabled {
        list.push((6, Box::new(Vibrato::new(fs, &cfg.vibrato))));
    }
    if cfg.flanger.enabled {
        list.push((7, Box::new(Flanger::new(fs, &cfg.flanger))));
    }
    if cfg.phaser.enabled {
        list.push((8, Box::new(Phaser::new(fs, &cfg.phaser))));
    }
    if cfg.tremolo.enabled {
        list.push((9, Box::new(Tremolo::new(fs, &cfg.tremolo))));
    }
    if cfg.auto_wah.enabled {
        list.push((10, Box::new(AutoWah::new(fs, &cfg.auto_wah))));
    }
    if cfg.trance_gate.enabled {
        list.push((11, Box::new(TranceGate::new(fs, &cfg.trance_gate))));
    }
    list
}

fn wides(cfg: &FxCfg, fs: f32) -> Wides {
    let mut list: Wides = Vec::new();
    if cfg.doubler.enabled {
        list.push((0, Box::new(Doubler::new(fs, &cfg.doubler))));
    }
    if cfg.auto_pan.enabled {
        list.push((1, Box::new(AutoPan::new(fs, &cfg.auto_pan))));
    }
    list
}

pub(crate) struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    pub fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(2)], pos: 0 }
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos += 1;
        if self.pos == self.buf.len() {
            self.pos = 0;
        }
    }

    #[inline]
    pub fn tap(&self, d: usize) -> f32 {
        let n = self.buf.len();
        self.buf[(self.pos + n - d.clamp(1, n)) % n]
    }

    #[inline]
    pub fn tap_frac(&self, d: f32) -> f32 {
        let i = d.floor();
        let f = d - i;
        let a = self.tap(i as usize);
        let b = self.tap(i as usize + 1);
        a + (b - a) * f
    }

    pub fn adopt(&mut self, old: &Delay) {
        if self.buf.len() == old.buf.len() {
            self.buf.copy_from_slice(&old.buf);
            self.pos = old.pos;
        }
    }
}

#[derive(Clone, Copy)]
pub struct Lp1 {
    a: f32,
    z: f32,
}

impl Lp1 {
    pub fn new(fs: f32, hz: f32) -> Self {
        Self { a: 1.0 - (-std::f32::consts::TAU * hz / fs).exp(), z: 0.0 }
    }

    pub fn state(&self) -> f32 {
        self.z
    }

    pub fn set_state(&mut self, z: f32) {
        self.z = z;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.z += self.a * (x - self.z);
        self.z
    }
}

#[inline]
fn soften(x: f32) -> f32 {
    let a = x.abs();
    if a <= SOFT_KNEE {
        x
    } else {
        let room = 1.0 - SOFT_KNEE;
        x.signum() * (SOFT_KNEE + room * ((a - SOFT_KNEE) / room).tanh())
    }
}

struct Glue {
    comp: Compressor,
    coef: f32,
    power: f32,
}

impl Glue {
    fn new(fs: f32) -> Self {
        Self { comp: Compressor::new(fs, &GLUE), coef: time_coef(fs, GLUE_LEVEL_MS), power: 0.0 }
    }

    fn adopt(&mut self, old: &Glue) {
        self.comp.adopt(&old.comp);
        self.power = old.power;
    }

    #[inline]
    fn gain(&mut self, l: f32, r: f32) -> f32 {
        self.power = self.coef * self.power + (1.0 - self.coef) * 0.5 * (l * l + r * r);
        self.comp.reduction_for(self.power.sqrt())
    }
}

struct Lane {
    note_tune: Option<Shifter>,
    autotune: Option<Shifter>,
    pitch: Option<Shifter>,
    robot: Option<Robot>,
    vocoder: Option<Vocoder>,
    bass: Option<Bass>,
    telephone: Option<Telephone>,
    extras: Extras,
}

impl Lane {
    fn new(cfg: &FxCfg, fs: f32) -> Self {
        Self {
            note_tune: cfg.note_tune.enabled.then(|| Shifter::note_tune(fs, &cfg.note_tune)),
            autotune: cfg.autotune.enabled.then(|| Shifter::autotune(fs, &cfg.autotune)),
            pitch: cfg.pitch.enabled.then(|| Shifter::voice(fs, cfg.pitch.semitones, cfg.pitch.formant)),
            robot: cfg.robot.enabled.then(|| Robot::new(fs, &cfg.robot)),
            vocoder: cfg.vocoder.enabled.then(|| Vocoder::new(fs, &cfg.vocoder)),
            bass: cfg.bass.enabled.then(|| Bass::new(fs, &cfg.bass)),
            telephone: cfg.telephone.enabled.then(|| Telephone::new(fs, &cfg.telephone)),
            extras: extras(cfg, fs),
        }
    }

    fn is_empty(&self) -> bool {
        self.note_tune.is_none()
            && self.autotune.is_none()
            && self.pitch.is_none()
            && self.robot.is_none()
            && self.vocoder.is_none()
            && self.bass.is_none()
            && self.telephone.is_none()
            && self.extras.is_empty()
    }

    fn adopt(&mut self, old: &Lane) {
        if let (Some(a), Some(b)) = (&mut self.note_tune, &old.note_tune) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.autotune, &old.autotune) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.pitch, &old.pitch) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.robot, &old.robot) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.vocoder, &old.vocoder) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.bass, &old.bass) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.telephone, &old.telephone) {
            a.adopt(b);
        }
        for (id, e) in self.extras.iter_mut() {
            if let Some((_, o)) = old.extras.iter().find(|(j, _)| j == id) {
                e.adopt_any(o.as_any());
            }
        }
    }

    #[inline]
    fn process(&mut self, mut m: f32) -> f32 {
        if let Some(s) = &mut self.note_tune {
            m = s.process(m);
        }
        if let Some(s) = &mut self.autotune {
            m = s.process(m);
        }
        if let Some(s) = &mut self.pitch {
            m = s.process(m);
        }
        if let Some(s) = &mut self.robot {
            m = s.process(m);
        }
        if let Some(s) = &mut self.vocoder {
            m = s.process(m);
        }
        if let Some(s) = &mut self.bass {
            m = s.process(m);
        }
        if let Some(s) = &mut self.telephone {
            m = s.process(m);
        }
        for (_, e) in self.extras.iter_mut() {
            m = e.run(m);
        }
        m
    }
}

pub struct Rack {
    in_ch: usize,
    out_ch: usize,
    lanes: Vec<Lane>,
    spatial: Option<Spatial>,
    chorus: Option<Chorus>,
    wides: Wides,
    echo: Option<Echo>,
    reverbs: Vec<(usize, f32, Reverb)>,
    duck: f32,
    follower: f32,
    follow_attack: f32,
    follow_release: f32,
    glue: Glue,
    inserts: bool,
    active: bool,
}

impl Rack {
    pub fn new(cfg: &FxCfg, fs: f32, in_ch: usize) -> Self {
        let spatial = cfg.spatial.enabled.then(|| Spatial::new(fs, &cfg.spatial));
        let chorus = cfg.chorus.enabled.then(|| Chorus::new(fs, &cfg.chorus));
        let wides = wides(cfg, fs);
        let echo = cfg.echo.enabled.then(|| Echo::new(fs, &cfg.echo));
        let reverbs: Vec<(usize, f32, Reverb)> = cfg.reverbs_enabled().map(|(i, r)| (i, r.mix.clamp(0.0, 1.0), Reverb::new(fs, r))).collect();
        let lane_count = if spatial.is_some() || in_ch < 2 { 1 } else { 2 };
        let mut lanes: Vec<Lane> = (0..lane_count).map(|_| Lane::new(cfg, fs)).collect();
        if lanes[0].is_empty() {
            lanes.clear();
        }
        let inserts = !lanes.is_empty() || spatial.is_some();
        let active = inserts || chorus.is_some() || !wides.is_empty() || echo.is_some() || !reverbs.is_empty();
        Self {
            in_ch,
            out_ch: in_ch.max(2),
            lanes,
            spatial,
            chorus,
            wides,
            echo,
            reverbs,
            duck: cfg.duck.clamp(0.0, 1.0),
            follower: 0.0,
            follow_attack: 1.0 - (-1.0 / (DUCK_ATTACK_MS * 0.001 * fs)).exp(),
            follow_release: 1.0 - (-1.0 / (DUCK_RELEASE_MS * 0.001 * fs)).exp(),
            glue: Glue::new(fs),
            inserts,
            active,
        }
    }

    pub fn adopt(&mut self, old: &Rack) {
        for (a, b) in self.lanes.iter_mut().zip(old.lanes.iter()) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.spatial, &old.spatial) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.chorus, &old.chorus) {
            a.adopt(b);
        }
        for (id, w) in self.wides.iter_mut() {
            if let Some((_, o)) = old.wides.iter().find(|(j, _)| j == id) {
                w.adopt_any(o.as_any());
            }
        }
        if let (Some(a), Some(b)) = (&mut self.echo, &old.echo) {
            a.adopt(b);
        }
        for (i, _, rev) in self.reverbs.iter_mut() {
            if let Some((_, _, o)) = old.reverbs.iter().find(|(j, _, _)| j == i) {
                rev.adopt(o);
            }
        }
        self.follower = old.follower;
        self.glue.adopt(&old.glue);
    }

    pub fn tune(&self) -> Option<(f32, f32, f32)> {
        self.lanes.first().and_then(|l| l.autotune.as_ref().or(l.note_tune.as_ref())).map(|a| a.readout())
    }

    pub fn process(&mut self, input: &[f32], out: &mut [f32]) {
        let n = self.in_ch;
        let oc = self.out_ch;
        if !self.active {
            for (frame, o) in input.chunks_exact(n).zip(out.chunks_exact_mut(oc)) {
                o[..n].copy_from_slice(frame);
                if n == 1 {
                    o[1] = frame[0];
                }
            }
            return;
        }
        for (frame, o) in input.chunks_exact(n).zip(out.chunks_exact_mut(oc)) {
            let (mut l, mut r);
            let level = (frame.iter().sum::<f32>() / n as f32).abs();
            let rate = if level > self.follower { self.follow_attack } else { self.follow_release };
            self.follower += rate * (level - self.follower);
            let ducked = 1.0 - self.duck * (self.follower / DUCK_FULL_LEVEL).min(1.0);
            let right_in = if n > 1 { frame[1] } else { frame[0] };
            if let Some(spatial) = &mut self.spatial {
                let mut m = frame.iter().sum::<f32>() / n as f32;
                if let Some(lane) = self.lanes.first_mut() {
                    m = lane.process(m);
                }
                (l, r) = spatial.process(m);
            } else if self.lanes.len() > 1 {
                l = self.lanes[0].process(frame[0]);
                r = self.lanes[1].process(right_in);
            } else if let Some(lane) = self.lanes.first_mut() {
                l = lane.process(frame[0]);
                r = l;
            } else {
                l = frame[0];
                r = right_in;
            }
            if let Some(c) = &mut self.chorus {
                (l, r) = c.process(l, r);
            }
            for (_, w) in self.wides.iter_mut() {
                (l, r) = w.run(l, r);
            }
            if let Some(e) = &mut self.echo {
                let (ewl, ewr) = e.process(l, r);
                l += ewl * ducked;
                r += ewr * ducked;
            }
            let (mut wl, mut wr) = (0.0, 0.0);
            for (_, mix, rev) in self.reverbs.iter_mut() {
                let (a, b) = rev.process(l, r);
                wl += a * *mix;
                wr += b * *mix;
            }
            wl *= ducked;
            wr *= ducked;
            let dry_mid = 0.5 * (l + r);
            let g = self.glue.gain(l + wl, r + wr);
            for (c, v) in o.iter_mut().enumerate() {
                *v = match c {
                    0 => soften((l + wl) * g),
                    1 => soften((r + wr) * g),
                    _ if self.inserts => soften(dry_mid * g),
                    _ => frame[c] * g,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests;
