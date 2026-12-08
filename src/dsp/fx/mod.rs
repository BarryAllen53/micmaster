mod color;
mod psola;
mod reverb;
mod spatial;
mod vocoder;

use crate::config::FxCfg;
use color::{Bass, Chorus, Echo, Robot, Telephone};
use psola::Shifter;
use reverb::Reverb;
use spatial::Spatial;
use vocoder::Vocoder;

pub use psola::SCALE_NAMES;

const SOFT_KNEE: f32 = 0.9;

pub struct Delay {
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

pub struct Rack {
    in_ch: usize,
    out_ch: usize,
    autotune: Option<Shifter>,
    pitch: Option<Shifter>,
    robot: Option<Robot>,
    vocoder: Option<Vocoder>,
    bass: Option<Bass>,
    telephone: Option<Telephone>,
    spatial: Option<Spatial>,
    chorus: Option<Chorus>,
    echo: Option<Echo>,
    reverbs: Vec<(usize, f32, Reverb)>,
    inserts: bool,
    active: bool,
}

impl Rack {
    pub fn new(cfg: &FxCfg, fs: f32, in_ch: usize) -> Self {
        let autotune = cfg.autotune.enabled.then(|| Shifter::autotune(fs, &cfg.autotune));
        let pitch = cfg.pitch.enabled.then(|| Shifter::pitch(fs, cfg.pitch.semitones));
        let robot = cfg.robot.enabled.then(|| Robot::new(fs, &cfg.robot));
        let vocoder = cfg.vocoder.enabled.then(|| Vocoder::new(fs, &cfg.vocoder));
        let bass = cfg.bass.enabled.then(|| Bass::new(fs, &cfg.bass));
        let telephone = cfg.telephone.enabled.then(|| Telephone::new(fs, &cfg.telephone));
        let spatial = cfg.spatial.enabled.then(|| Spatial::new(fs, &cfg.spatial));
        let chorus = cfg.chorus.enabled.then(|| Chorus::new(fs, &cfg.chorus));
        let echo = cfg.echo.enabled.then(|| Echo::new(fs, &cfg.echo));
        let reverbs: Vec<(usize, f32, Reverb)> =
            cfg.reverbs_enabled().map(|(i, r)| (i, r.mix.clamp(0.0, 1.0), Reverb::new(fs, r))).collect();
        let inserts = autotune.is_some()
            || pitch.is_some()
            || robot.is_some()
            || vocoder.is_some()
            || bass.is_some()
            || telephone.is_some()
            || spatial.is_some();
        let active = inserts || chorus.is_some() || echo.is_some() || !reverbs.is_empty();
        Self {
            in_ch,
            out_ch: in_ch.max(2),
            autotune,
            pitch,
            robot,
            vocoder,
            bass,
            telephone,
            spatial,
            chorus,
            echo,
            reverbs,
            inserts,
            active,
        }
    }

    pub fn adopt(&mut self, old: &Rack) {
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
        if let (Some(a), Some(b)) = (&mut self.spatial, &old.spatial) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.chorus, &old.chorus) {
            a.adopt(b);
        }
        if let (Some(a), Some(b)) = (&mut self.echo, &old.echo) {
            a.adopt(b);
        }
        for (i, _, rev) in self.reverbs.iter_mut() {
            if let Some((_, _, o)) = old.reverbs.iter().find(|(j, _, _)| j == i) {
                rev.adopt(o);
            }
        }
    }

    pub fn tune(&self) -> Option<(f32, f32)> {
        self.autotune.as_ref().map(|a| a.readout())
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
            if self.inserts {
                let mut m = frame.iter().sum::<f32>() / n as f32;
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
                (l, r) = match &mut self.spatial {
                    Some(s) => s.process(m),
                    None => (m, m),
                };
            } else {
                l = frame[0];
                r = if n > 1 { frame[1] } else { frame[0] };
            }
            if let Some(c) = &mut self.chorus {
                (l, r) = c.process(l, r);
            }
            if let Some(e) = &mut self.echo {
                (l, r) = e.process(l, r);
            }
            let (mut wl, mut wr) = (0.0, 0.0);
            for (_, mix, rev) in self.reverbs.iter_mut() {
                let (a, b) = rev.process(l, r);
                wl += a * *mix;
                wr += b * *mix;
            }
            let dry_mid = 0.5 * (l + r);
            for (c, v) in o.iter_mut().enumerate() {
                *v = match c {
                    0 => soften(l + wl),
                    1 => soften(r + wr),
                    _ if self.inserts => soften(dry_mid),
                    _ => frame[c],
                };
            }
        }
    }
}

#[cfg(test)]
mod tests;
