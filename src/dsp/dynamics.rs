use super::resampler::hermite;
use super::{db_to_lin, lin_to_db, peak, pow_to_db, power, scale, time_coef};
use crate::config::{CompressorCfg, GateCfg, LevelerCfg, LimiterCfg};
use std::collections::VecDeque;

pub struct Compressor {
    enabled: bool,
    threshold: f32,
    ratio: f32,
    knee: f32,
    attack: f32,
    release: f32,
    makeup: f32,
    smoothed: f32,
    pub gain_reduction_db: f32,
}

impl Compressor {
    pub fn new(fs: f32, c: &CompressorCfg) -> Self {
        Self {
            enabled: c.enabled,
            threshold: c.threshold_db,
            ratio: c.ratio.max(1.0),
            knee: c.knee_db.max(0.0),
            attack: time_coef(fs, c.attack_ms),
            release: time_coef(fs, c.release_ms),
            makeup: db_to_lin(c.makeup_db),
            smoothed: 0.0,
            gain_reduction_db: 0.0,
        }
    }

    #[inline]
    fn static_curve(&self, x_db: f32) -> f32 {
        let over = x_db - self.threshold;
        let slope = 1.0 / self.ratio - 1.0;
        if 2.0 * over < -self.knee {
            0.0
        } else if self.knee > 0.0 && 2.0 * over.abs() <= self.knee {
            slope * (over + self.knee / 2.0).powi(2) / (2.0 * self.knee)
        } else {
            slope * over
        }
    }

    #[inline]
    pub fn reduction_for(&mut self, detector: f32) -> f32 {
        let target = -self.static_curve(lin_to_db(detector.abs()));
        let coef = if target > self.smoothed { self.attack } else { self.release };
        self.smoothed = coef * self.smoothed + (1.0 - coef) * target;
        self.gain_reduction_db = self.smoothed;
        db_to_lin(-self.smoothed)
    }

    #[inline]
    pub fn gain(&mut self, key: f32) -> f32 {
        if !self.enabled {
            return 1.0;
        }
        self.reduction_for(key) * self.makeup
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if self.enabled {
            let g = self.gain(peak(x));
            scale(x, g);
        }
    }
}

const SPEECH_VAD: f32 = 0.5;
const FOCUS_SLOPE: f32 = 3.0;
const FOCUS_MAX_DB: f32 = 30.0;
const FOCUS_DELAY_MS: f32 = 50.0;
const SUSTAIN_SLACK_DB: f32 = 6.0;
const VOICE_MARGIN_DB: f32 = 20.0;
const FULL_MUTE_DB: f32 = -90.0;
const SILENT_GAIN: f32 = 0.01;
const OWN_VOICE_VAD: f32 = 0.8;
const OWN_VOICE_WINDOW_DB: f32 = 12.0;

pub struct Gate {
    enabled: bool,
    open_threshold: f32,
    close_threshold: f32,
    floor: f32,
    attack: f32,
    release: f32,
    hold_samples: u32,
    hold_left: u32,
    env_attack: f32,
    env_release: f32,
    env: f32,
    gain: f32,
    use_vad: bool,
    focus_db: f32,
    focus_env: f32,
    focus_env_release: f32,
    focus_attack: f32,
    focus_release: f32,
    focus_delay: u32,
    ignore_quieter_db: Option<f32>,
    own_voice_db: f32,
    own_voice_rise: f32,
    own_voice_fall: f32,
    pub silence_samples: u32,
    pub open: bool,
}

impl Gate {
    pub fn new(fs: f32, c: &GateCfg) -> Self {
        Self {
            enabled: c.enabled,
            open_threshold: c.threshold_db,
            close_threshold: c.threshold_db - c.hysteresis_db.max(0.0),
            floor: if c.range_db <= FULL_MUTE_DB { 0.0 } else { db_to_lin(c.range_db.min(0.0)) },
            attack: time_coef(fs, c.attack_ms),
            release: time_coef(fs, c.release_ms),
            hold_samples: (c.hold_ms.max(0.0) * 0.001 * fs) as u32,
            hold_left: 0,
            env_attack: time_coef(fs, 0.3),
            env_release: time_coef(fs, 40.0),
            env: 0.0,
            gain: 1.0,
            use_vad: c.use_voice_detection,
            focus_db: 0.0,
            focus_env: 0.0,
            focus_env_release: time_coef(fs, 15.0),
            focus_attack: time_coef(fs, 25.0),
            focus_release: time_coef(fs, 0.3),
            focus_delay: (FOCUS_DELAY_MS * 0.001 * fs) as u32,
            ignore_quieter_db: (c.ignore_quieter_db > 0.0).then_some(c.ignore_quieter_db),
            own_voice_db: c.threshold_db,
            own_voice_rise: time_coef(fs, 250.0),
            own_voice_fall: time_coef(fs, 1500.0),
            silence_samples: u32::MAX,
            open: true,
        }
    }

    pub fn adopt(&mut self, old: &Gate) {
        self.env = old.env;
        self.gain = old.gain;
        self.open = old.open;
        self.hold_left = old.hold_left.min(self.hold_samples);
        self.silence_samples = old.silence_samples;
        self.own_voice_db = old.own_voice_db;
        self.focus_db = old.focus_db;
        self.focus_env = old.focus_env;
    }

    fn loud_enough(&self, level: f32) -> bool {
        let slack = if self.speaking() { SUSTAIN_SLACK_DB } else { 0.0 };
        self.ignore_quieter_db.is_none_or(|m| level > self.own_voice_db - m - slack)
    }

    fn learn_own_voice(&mut self, level: f32, vad: f32) {
        if vad > OWN_VOICE_VAD && level > self.open_threshold && level > self.own_voice_db - OWN_VOICE_WINDOW_DB {
            let c = if level > self.own_voice_db { self.own_voice_rise } else { self.own_voice_fall };
            self.own_voice_db += (1.0 - c) * (level - self.own_voice_db);
        }
    }

    pub fn speaking(&self) -> bool {
        self.silence_samples < self.hold_samples
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], vad: f32) {
        let a = peak(x);
        let c = if a > self.env { self.env_attack } else { self.env_release };
        self.env = c * self.env + (1.0 - c) * a;
        let level = lin_to_db(self.env);
        let c = if a > self.focus_env { self.env_attack } else { self.focus_env_release };
        self.focus_env = c * self.focus_env + (1.0 - c) * a;
        let voice_level = lin_to_db(self.focus_env);
        self.learn_own_voice(level, vad);
        let voice = vad > SPEECH_VAD && self.loud_enough(voice_level);
        if voice {
            self.silence_samples = 0;
        } else {
            self.silence_samples = self.silence_samples.saturating_add(1);
        }
        if !self.enabled {
            self.open = true;
            return;
        }
        if self.use_vad {
            if voice && level > self.open_threshold - VOICE_MARGIN_DB {
                self.open = true;
            } else if !self.speaking() {
                self.open = false;
            }
        } else if level > self.open_threshold {
            self.open = true;
            self.hold_left = self.hold_samples;
        } else if level < self.close_threshold {
            if self.hold_left > 0 {
                self.hold_left -= 1;
            } else {
                self.open = false;
            }
        } else if self.open {
            self.hold_left = self.hold_samples;
        }
        let target = if self.open { 1.0 } else { self.floor };
        let coef = if target > self.gain { self.attack } else { self.release };
        self.gain = coef * self.gain + (1.0 - coef) * target;
        if target == 0.0 && self.gain < SILENT_GAIN {
            self.gain = 0.0;
        }
        let g = self.gain * self.focus_gain(voice_level);
        scale(x, g);
    }

    fn focus_gain(&mut self, level: f32) -> f32 {
        let Some(margin) = self.ignore_quieter_db.filter(|_| self.use_vad) else {
            return 1.0;
        };
        let under = self.own_voice_db - margin - level;
        let paused = self.silence_samples > self.focus_delay;
        let target = if paused && under > 0.0 { (under * FOCUS_SLOPE).min(FOCUS_MAX_DB) } else { 0.0 };
        let c = if target > self.focus_db { self.focus_attack } else { self.focus_release };
        self.focus_db = c * self.focus_db + (1.0 - c) * target;
        if self.focus_db < 0.01 {
            1.0
        } else {
            db_to_lin(-self.focus_db)
        }
    }
}

const LEVELER_IGNORE_DB: f32 = 30.0;

pub struct Leveler {
    enabled: bool,
    target: f32,
    max_boost: f32,
    max_cut: f32,
    rms_coef: f32,
    gain_coef: f32,
    cut_coef: f32,
    power: f32,
    gain_db: f32,
}

impl Leveler {
    pub fn new(fs: f32, c: &LevelerCfg) -> Self {
        Self {
            enabled: c.enabled,
            target: c.target_db,
            max_boost: c.max_boost_db.max(0.0),
            max_cut: c.max_cut_db.max(0.0),
            rms_coef: time_coef(fs, 300.0),
            gain_coef: time_coef(fs, c.speed_ms.max(50.0)),
            cut_coef: time_coef(fs, c.speed_ms.max(50.0) / 4.0),
            power: db_to_lin(c.target_db).powi(2),
            gain_db: 0.0,
        }
    }

    pub fn adopt(&mut self, old: &Leveler) {
        self.power = old.power;
        self.gain_db = old.gain_db.clamp(-self.max_cut, self.max_boost);
    }

    pub fn gain_db(&self) -> f32 {
        if self.enabled {
            self.gain_db
        } else {
            0.0
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32], speaking: bool) {
        if !self.enabled {
            return;
        }
        if speaking {
            self.power = self.rms_coef * self.power + (1.0 - self.rms_coef) * power(x);
            let level = pow_to_db(self.power);
            if level >= self.target - LEVELER_IGNORE_DB {
                let want = (self.target - level).clamp(-self.max_cut, self.max_boost);
                let coef = if want < self.gain_db { self.cut_coef } else { self.gain_coef };
                self.gain_db = coef * self.gain_db + (1.0 - coef) * want;
            }
        }
        scale(x, db_to_lin(self.gain_db));
    }
}

pub struct Limiter {
    enabled: bool,
    ceiling: f32,
    release: f32,
    len: usize,
    true_peak: bool,
    channels: usize,
    history: Vec<[f32; 4]>,
    delay: Vec<f32>,
    delay_pos: usize,
    window: Vec<f32>,
    pos: usize,
    minq: VecDeque<(u64, f32)>,
    idx: u64,
    held: f32,
    sum: f64,
    pub gain_reduction_db: f32,
}

impl Limiter {
    pub fn new(fs: f32, c: &LimiterCfg, channels: usize) -> Self {
        let len = ((c.lookahead_ms.max(0.1) * 0.001 * fs) as usize).max(1);
        Self {
            enabled: c.enabled,
            ceiling: db_to_lin(c.ceiling_db.min(0.0)),
            release: time_coef(fs, c.release_ms),
            len,
            true_peak: c.true_peak,
            channels,
            history: vec![[0.0; 4]; channels],
            delay: vec![0.0; (len + 1) * channels],
            delay_pos: 0,
            window: vec![1.0; len],
            pos: 0,
            minq: VecDeque::with_capacity(len + 2),
            idx: 0,
            held: 1.0,
            sum: len as f64,
            gain_reduction_db: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let mut a = 0f32;
        for (h, &v) in self.history.iter_mut().zip(x.iter()) {
            *h = [h[1], h[2], h[3], v];
            let p = if self.true_peak { [0.25f32, 0.5, 0.75].iter().fold(v.abs(), |m, &t| m.max(hermite(h, t).abs())) } else { v.abs() };
            a = a.max(p);
        }
        let req = if a > self.ceiling { self.ceiling / a } else { 1.0 };
        while matches!(self.minq.back(), Some(&(_, v)) if v >= req) {
            self.minq.pop_back();
        }
        self.minq.push_back((self.idx, req));
        while matches!(self.minq.front(), Some(&(i, _)) if i + (self.len as u64) + 1 < self.idx) {
            self.minq.pop_front();
        }
        self.idx += 1;
        let m = self.minq.front().map_or(1.0, |&(_, v)| v);
        self.held = if m < self.held { m } else { m + (self.held - m) * self.release };
        self.sum += self.held as f64 - self.window[self.pos] as f64;
        self.window[self.pos] = self.held;
        let g = ((self.sum / self.len as f64) as f32).min(1.0);
        self.pos = (self.pos + 1) % self.len;
        let base = self.delay_pos * self.channels;
        for (slot, v) in self.delay[base..base + self.channels].iter_mut().zip(x.iter_mut()) {
            let delayed = *slot;
            *slot = *v;
            *v = (delayed * g).clamp(-self.ceiling, self.ceiling);
        }
        self.delay_pos = (self.delay_pos + 1) % (self.len + 1);
        self.gain_reduction_db = 0.0 - lin_to_db(g);
    }
}
