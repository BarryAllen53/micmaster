use super::autotone::AutoTone;
use super::breath::BreathReducer;
use super::clipper::Clipper;
use super::deesser::DeEsser;
use super::dynamics::{Compressor, Gate, Leveler, Limiter};
use super::dyneq::DynamicEq;
use super::exciter::Exciter;
use super::filters::{Biquad, Equalizer};
use super::fx::Rack;
use super::master::AutoMaster;
use super::multiband::Multiband;
use super::noiseguard::NoiseGuard;
use super::noisereduction::NoiseReducer;
use super::opto::OptoCompressor;
use super::popfilter::PopFilter;
use super::resampler::Resampler;
use super::resonance::Resonance;
use super::saturation::Saturator;
use super::smart::SmartMix;
use super::{db_to_lin, lin_to_db, peak, scale};
use crate::config::Config;
use crate::meters::Meters;
use nnnoiseless::DenoiseState;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const FRAME: usize = DenoiseState::FRAME_SIZE;
pub const DENOISE_RATE: f32 = 48000.0;
const PCM_SCALE: f32 = 32768.0;
const RETIRED_CAPACITY: usize = 16;
const LOOKAHEAD_SECONDS: f32 = 0.03;
const WARMUP_SECONDS: f32 = 0.4;
const FADE_IN_SECONDS: f32 = 0.08;

pub struct FrontSettings {
    input_gain: f32,
    high_pass: Option<Vec<[Biquad; 2]>>,
    denoise_enabled: bool,
}

impl FrontSettings {
    pub fn new(cfg: &Config, fs: f32, channels: usize) -> Self {
        let f = cfg.high_pass.freq;
        Self {
            input_gain: db_to_lin(cfg.input_gain_db),
            high_pass: cfg.high_pass.enabled.then(|| vec![[Biquad::highpass(fs, f, 0.541), Biquad::highpass(fs, f, 1.307)]; channels]),
            denoise_enabled: cfg.noise_suppression.enabled,
        }
    }
}

struct Direct {
    state: Box<DenoiseState<'static>>,
    pcm_in: [f32; FRAME],
    pcm_out: [f32; FRAME],
}

struct Converted {
    state: Box<DenoiseState<'static>>,
    down: Resampler,
    up: Resampler,
    step_down: f64,
    step_up: f64,
    collected: [f32; FRAME],
    filled: usize,
    pcm_out: [f32; FRAME],
    queue: VecDeque<f32>,
    vad: f32,
}

enum Denoiser {
    Direct(Box<Direct>),
    Converted(Box<Converted>),
}

impl Denoiser {
    fn new(fs: f32) -> Self {
        if (fs - DENOISE_RATE).abs() < 0.5 {
            return Denoiser::Direct(Box::new(Direct { state: DenoiseState::new(), pcm_in: [0.0; FRAME], pcm_out: [0.0; FRAME] }));
        }
        let mut queue = VecDeque::with_capacity(FRAME * 8);
        queue.extend(std::iter::repeat_n(0.0, FRAME + 64));
        Denoiser::Converted(Box::new(Converted {
            state: DenoiseState::new(),
            down: Resampler::new(fs, DENOISE_RATE, 1),
            up: Resampler::new(DENOISE_RATE, fs, 1),
            step_down: (fs / DENOISE_RATE) as f64,
            step_up: (DENOISE_RATE / fs) as f64,
            collected: [0.0; FRAME],
            filled: 0,
            pcm_out: [0.0; FRAME],
            queue,
            vad: 0.0,
        }))
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) -> f32 {
        match self {
            Denoiser::Direct(d) => {
                for (p, v) in d.pcm_in.iter_mut().zip(input) {
                    *p = v * PCM_SCALE;
                }
                let vad = d.state.process_frame(&mut d.pcm_out, &d.pcm_in);
                for (o, p) in output.iter_mut().zip(d.pcm_out.iter()) {
                    *o = p / PCM_SCALE;
                }
                vad
            }
            Denoiser::Converted(c) => {
                let Converted { state, down, up, step_down, step_up, collected, filled, pcm_out, queue, vad } = &mut **c;
                for (x, o) in input.iter().zip(output.iter_mut()) {
                    down.push(&[x * PCM_SCALE], *step_down, |s| {
                        collected[*filled] = s[0];
                        *filled += 1;
                        if *filled == FRAME {
                            *filled = 0;
                            *vad = state.process_frame(pcm_out, collected);
                            if queue.len() < FRAME * 6 {
                                queue.extend(pcm_out.iter().copied());
                            }
                        }
                    });
                    let mut y = [0f32];
                    up.pull(*step_up, &mut y, |s| s[0] = queue.pop_front().unwrap_or(0.0));
                    *o = y[0] / PCM_SCALE;
                }
                *vad
            }
        }
    }
}

struct Front {
    settings: FrontSettings,
    channels: usize,
    voice: Option<Denoiser>,
    denoisers: Vec<Denoiser>,
    single_in: Vec<f32>,
    single_out: Vec<f32>,
    mono: Vec<f32>,
}

impl Front {
    fn new(settings: FrontSettings, fs: f32, channels: usize) -> Self {
        Self {
            settings,
            channels,
            voice: (channels > 1).then(|| Denoiser::new(fs)),
            denoisers: (0..channels).map(|_| Denoiser::new(fs)).collect(),
            single_in: vec![0.0; FRAME],
            single_out: vec![0.0; FRAME],
            mono: vec![0.0; FRAME],
        }
    }

    fn apply(&mut self, next: FrontSettings) {
        let high_pass = match (&self.settings.high_pass, next.high_pass) {
            (Some(old), Some(new)) => Some(old.iter().zip(new.iter()).map(|([a, b], [na, nb])| [a.retuned(na), b.retuned(nb)]).collect()),
            (_, other) => other,
        };
        self.settings = FrontSettings { high_pass, ..next };
    }

    fn process(&mut self, buf: &mut [f32]) -> f32 {
        let c = self.channels;
        let s = &mut self.settings;
        for frame in buf.chunks_exact_mut(c) {
            for (i, v) in frame.iter_mut().enumerate() {
                let mut x = *v * s.input_gain;
                if let Some(hp) = &mut s.high_pass {
                    let [a, b] = &mut hp[i];
                    x = b.process(a.process(x));
                }
                *v = x;
            }
        }
        let denoise = s.denoise_enabled;
        if self.voice.is_some() {
            for (t, v) in self.mono.iter_mut().enumerate() {
                *v = buf[t * c..(t + 1) * c].iter().sum::<f32>() / c as f32;
            }
        }
        let mut vad = 0.0;
        if denoise || c == 1 {
            for ch in 0..c {
                for (t, v) in self.single_in.iter_mut().enumerate() {
                    *v = buf[t * c + ch];
                }
                vad = self.denoisers[ch].process(&self.single_in, &mut self.single_out);
                if denoise {
                    for (t, v) in self.single_out.iter().enumerate() {
                        buf[t * c + ch] = *v;
                    }
                }
            }
        }
        if let Some(voice) = &mut self.voice {
            vad = voice.process(&self.mono, &mut self.single_out);
        }
        vad
    }
}

#[derive(Default)]
struct Stats {
    out_peak: f32,
    comp_gr: f32,
    nr_db: f32,
    guard_gr: f32,
    mb_gr: f32,
    lim_gr: f32,
    pop_gr: f32,
    dyn_gr: f32,
    opto_gr: f32,
    master_gr: f32,
    deess_gr: f32,
    clip_gr: f32,
    breath_active: bool,
}

#[derive(Clone)]
struct Lookahead {
    frames: Vec<Vec<f32>>,
    vads: Vec<f32>,
    pos: usize,
}

impl Lookahead {
    fn new(fs: f32, channels: usize) -> Self {
        let n = ((LOOKAHEAD_SECONDS * fs / FRAME as f32).round() as usize).max(1);
        Self { frames: vec![vec![0.0; FRAME * channels]; n], vads: vec![0.0; n], pos: 0 }
    }

    fn push(&mut self, buf: &mut [f32], vad: f32) -> f32 {
        let ahead = self.vads.iter().fold(vad, |a, v| a.max(*v));
        buf.swap_with_slice(&mut self.frames[self.pos]);
        self.vads[self.pos] = vad;
        self.pos = (self.pos + 1) % self.vads.len();
        ahead
    }
}

pub struct Chain {
    channels: usize,
    output_gain: f32,
    lookahead: Lookahead,
    noise: NoiseReducer,
    pop: PopFilter,
    gate: Gate,
    breath: BreathReducer,
    leveler: Leveler,
    eq_corrective: Equalizer,
    smart: SmartMix,
    resonance: Resonance,
    auto_tone: AutoTone,
    dynamic_eq: DynamicEq,
    compressor: Compressor,
    opto: OptoCompressor,
    eq_tone: Equalizer,
    multiband: Multiband,
    de_esser: DeEsser,
    exciter: Exciter,
    saturator: Saturator,
    eq_master: Equalizer,
    master_multiband: Multiband,
    auto_master: AutoMaster,
    guard: NoiseGuard,
    clipper: Clipper,
    limiter: Limiter,
}

impl Chain {
    pub fn new(cfg: &Config, fs: f32, channels: usize) -> Self {
        let n = channels;
        Self {
            channels,
            output_gain: db_to_lin(cfg.output_gain_db),
            lookahead: Lookahead::new(fs, n),
            noise: NoiseReducer::new(fs, &cfg.noise_reduction, n),
            pop: PopFilter::new(fs, &cfg.pop_filter, n),
            gate: Gate::new(fs, &cfg.gate),
            breath: BreathReducer::new(fs, &cfg.breath),
            leveler: Leveler::new(fs, &cfg.leveler),
            eq_corrective: Equalizer::new(fs, &cfg.eq_corrective, n),
            smart: SmartMix::new(fs, &cfg.smart_mix, n, cfg.input_device.as_ref().map_or("", |d| d.name.as_str())),
            resonance: Resonance::new(fs, &cfg.resonance, n),
            auto_tone: AutoTone::new(fs, &cfg.auto_tone, n),
            dynamic_eq: DynamicEq::new(fs, &cfg.dynamic_eq, n),
            compressor: Compressor::new(fs, &cfg.compressor),
            opto: OptoCompressor::new(fs, &cfg.opto),
            eq_tone: Equalizer::new(fs, &cfg.eq_tone, n),
            multiband: Multiband::new(fs, &cfg.multiband, n),
            de_esser: DeEsser::new(fs, &cfg.de_esser, n),
            exciter: Exciter::new(fs, &cfg.exciter, n),
            saturator: Saturator::new(fs, &cfg.saturation, n),
            eq_master: Equalizer::new(fs, &cfg.eq_master, n),
            master_multiband: Multiband::mastering(fs, &cfg.master_multiband, n),
            auto_master: AutoMaster::new(fs, &cfg.auto_master, n),
            guard: NoiseGuard::new(fs, &cfg.noise_guard, n),
            clipper: Clipper::new(&cfg.clipper),
            limiter: Limiter::new(fs, &cfg.limiter, n),
        }
    }

    fn adopt_state(&mut self, old: &Chain) {
        self.lookahead = old.lookahead.clone();
        self.noise.adopt(&old.noise);
        self.gate.adopt(&old.gate);
        self.guard.adopt(&old.guard);
        self.leveler.adopt(&old.leveler);
        self.auto_tone.adopt(&old.auto_tone);
        self.smart.adopt(&old.smart);
        self.resonance.adopt(&old.resonance);
        self.de_esser.adopt(&old.de_esser);
        self.auto_master.adopt(&old.auto_master);
    }

    fn process(&mut self, buf: &mut [f32], vad: f32) -> Stats {
        let mut st = Stats::default();
        self.auto_tone.update();
        self.smart.update();
        self.resonance.set_depth_scale(self.smart.resonance_scale());
        if self.de_esser.follow() {
            self.de_esser.retune(self.smart.deess_hz());
        }
        self.auto_master.update(self.smart.register());
        let vad = self.lookahead.push(buf, vad);
        for s in buf.chunks_exact_mut(self.channels) {
            self.noise.process(s, vad);
            self.pop.process(s);
            st.pop_gr = st.pop_gr.max(self.pop.gain_reduction_db);
            self.gate.process(s, vad);
            self.breath.process(s, self.gate.silence_samples);
            st.breath_active |= self.breath.active;
            self.leveler.process(s, self.gate.open && vad > 0.8);
            let speaking = self.gate.open && vad > 0.6;
            self.auto_tone.process(s, speaking);
            self.eq_corrective.process(s);
            self.smart.process(s, speaking, !self.gate.open && vad < 0.3);
            self.resonance.process(s, speaking);
            self.dynamic_eq.process(s);
            st.dyn_gr = st.dyn_gr.max(self.dynamic_eq.max_reduction_db);
            self.compressor.process(s);
            st.comp_gr = st.comp_gr.max(self.compressor.gain_reduction_db);
            self.opto.process(s);
            st.opto_gr = st.opto_gr.max(self.opto.gain_reduction_db);
            self.eq_tone.process(s);
            self.multiband.process(s);
            st.mb_gr = st.mb_gr.max(self.multiband.max_reduction_db());
            self.exciter.process(s);
            self.saturator.process(s);
            self.de_esser.process(s);
            st.deess_gr = st.deess_gr.max(self.de_esser.reduction_db);
            self.eq_master.process(s);
            self.master_multiband.process(s);
            st.master_gr = st.master_gr.max(self.master_multiband.max_reduction_db());
            self.auto_master.process(s, speaking);
            self.guard.process(s, self.gate.open, vad > 0.5);
            st.guard_gr = st.guard_gr.max(self.guard.reduction_db);
            scale(s, self.output_gain);
            self.clipper.process(s);
            st.clip_gr = st.clip_gr.max(self.clipper.reduction_db);
            self.limiter.process(s);
            st.lim_gr = st.lim_gr.max(self.limiter.gain_reduction_db);
            for v in s.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
            st.out_peak = st.out_peak.max(peak(s));
        }
        st.nr_db = self.noise.reduction_db();
        st
    }
}

pub struct UpdateSlot {
    fs: f32,
    channels: usize,
    pending: Option<(FrontSettings, Box<Chain>, Box<Rack>)>,
    retired: Vec<Chain>,
    retired_racks: Vec<Rack>,
}

pub type SharedUpdates = Arc<Mutex<UpdateSlot>>;

pub fn new_update_slot(fs: f32, channels: usize) -> SharedUpdates {
    Arc::new(Mutex::new(UpdateSlot { fs, channels, pending: None, retired: Vec::with_capacity(RETIRED_CAPACITY), retired_racks: Vec::with_capacity(RETIRED_CAPACITY) }))
}

pub fn submit_update(slot: &SharedUpdates, cfg: &Config) {
    let (fs, channels) = {
        let s = slot.lock().unwrap_or_else(|e| e.into_inner());
        (s.fs, s.channels)
    };
    let next = (FrontSettings::new(cfg, fs, channels), Box::new(Chain::new(cfg, fs, channels)), Box::new(Rack::new(&cfg.fx, fs, channels)));
    let _garbage = {
        let mut s = slot.lock().unwrap_or_else(|e| e.into_inner());
        let stale = s.pending.replace(next);
        let retired = std::mem::replace(&mut s.retired, Vec::with_capacity(RETIRED_CAPACITY));
        let retired_racks = std::mem::replace(&mut s.retired_racks, Vec::with_capacity(RETIRED_CAPACITY));
        (stale, retired, retired_racks)
    };
}

pub struct Processor {
    channels: usize,
    front: Front,
    chain: Box<Chain>,
    fading: Option<Box<Chain>>,
    finished: Option<Box<Chain>>,
    rack: Box<Rack>,
    rack_fading: Option<Box<Rack>>,
    rack_finished: Option<Box<Rack>>,
    out_channels: usize,
    chain_out: Vec<f32>,
    rack_old: Vec<f32>,
    age: usize,
    warmup: usize,
    fade_in: usize,
    raw: Vec<f32>,
    old_out: Vec<f32>,
    updates: SharedUpdates,
    meters: Arc<Meters>,
    bypass: Arc<AtomicBool>,
}

impl Processor {
    pub fn new(cfg: &Config, updates: SharedUpdates, meters: Arc<Meters>, bypass: Arc<AtomicBool>) -> Self {
        let (fs, channels) = {
            let s = updates.lock().unwrap_or_else(|e| e.into_inner());
            (s.fs, s.channels)
        };
        Self {
            channels,
            front: Front::new(FrontSettings::new(cfg, fs, channels), fs, channels),
            chain: Box::new(Chain::new(cfg, fs, channels)),
            fading: None,
            finished: None,
            rack: Box::new(Rack::new(&cfg.fx, fs, channels)),
            rack_fading: None,
            rack_finished: None,
            out_channels: channels.max(2),
            chain_out: vec![0.0; FRAME * channels],
            rack_old: vec![0.0; FRAME * channels.max(2)],
            age: 0,
            warmup: (WARMUP_SECONDS * fs) as usize,
            fade_in: (FADE_IN_SECONDS * fs) as usize,
            raw: vec![0.0; FRAME * channels],
            old_out: vec![0.0; FRAME * channels],
            updates,
            meters,
            bypass,
        }
    }

    fn poll_updates(&mut self) {
        let Ok(mut slot) = self.updates.try_lock() else {
            return;
        };
        if let Some(done) = self.finished.take() {
            if slot.retired.len() < slot.retired.capacity() {
                slot.retired.push(*done);
            } else {
                self.finished = Some(done);
            }
        }
        if let Some(done) = self.rack_finished.take() {
            if slot.retired_racks.len() < slot.retired_racks.capacity() {
                slot.retired_racks.push(*done);
            } else {
                self.rack_finished = Some(done);
            }
        }
        if self.fading.is_none() && self.finished.is_none() && self.rack_fading.is_none() && self.rack_finished.is_none() {
            if let Some((front, mut chain, mut rack)) = slot.pending.take() {
                self.front.apply(front);
                chain.adopt_state(&self.chain);
                rack.adopt(&self.rack);
                self.fading = Some(std::mem::replace(&mut self.chain, chain));
                self.rack_fading = Some(std::mem::replace(&mut self.rack, rack));
            }
        }
    }

    fn mix_rack(&mut self, buf: &[f32], out: &mut [f32], bypassed: bool) {
        if bypassed {
            let c = self.channels;
            for (frame, o) in buf.chunks_exact(c).zip(out.chunks_exact_mut(self.out_channels)) {
                o[..c].copy_from_slice(frame);
                if c == 1 {
                    o[1] = frame[0];
                }
            }
            self.rack_finished = self.rack_fading.take();
            return;
        }
        self.chain_out.copy_from_slice(buf);
        self.rack.process(&self.chain_out, out);
        if let Some(old) = self.rack_fading.as_mut() {
            old.process(&self.chain_out, &mut self.rack_old);
            let oc = self.out_channels;
            for (t, (frame, old_frame)) in out.chunks_exact_mut(oc).zip(self.rack_old.chunks_exact(oc)).enumerate() {
                let w = (t as f32 + 0.5) / FRAME as f32;
                for (v, o) in frame.iter_mut().zip(old_frame) {
                    *v = o + (*v - o) * w;
                }
            }
            self.rack_finished = self.rack_fading.take();
        }
    }

    fn warm_up(&mut self, out: &mut [f32]) {
        let end = self.warmup + self.fade_in;
        if self.age >= end {
            return;
        }
        let oc = self.out_channels;
        for frame in out.chunks_exact_mut(oc) {
            let gain = if self.age < self.warmup { 0.0 } else { (self.age - self.warmup) as f32 / self.fade_in as f32 };
            self.age += 1;
            for v in frame.iter_mut() {
                *v *= gain;
            }
        }
    }

    pub fn process(&mut self, buf: &mut [f32], out: &mut [f32]) {
        self.poll_updates();
        self.raw.copy_from_slice(buf);
        let in_peak = peak(buf);
        let vad = self.front.process(buf);
        let c = self.channels;

        let mut st = match self.fading.as_mut() {
            Some(old) => {
                self.old_out.copy_from_slice(buf);
                old.process(&mut self.old_out, vad);
                let st = self.chain.process(buf, vad);
                for (t, (frame, old_frame)) in buf.chunks_exact_mut(c).zip(self.old_out.chunks_exact(c)).enumerate() {
                    let w = (t as f32 + 0.5) / FRAME as f32;
                    for (v, o) in frame.iter_mut().zip(old_frame) {
                        *v = o + (*v - o) * w;
                    }
                }
                self.finished = self.fading.take();
                st
            }
            None => self.chain.process(buf, vad),
        };

        let bypassed = self.bypass.load(Ordering::Relaxed);
        if bypassed {
            buf.copy_from_slice(&self.raw);
            st.out_peak = in_peak;
        }
        self.mix_rack(buf, out, bypassed);
        self.warm_up(out);

        let m = &self.meters;
        m.input_db.set(lin_to_db(in_peak));
        m.output_db.set(lin_to_db(st.out_peak));
        m.vad.set(vad);
        m.gate_open.set(if self.chain.gate.open { 1.0 } else { 0.0 });
        m.breath.set(if st.breath_active { 1.0 } else { 0.0 });
        m.leveler_db.set(self.chain.leveler.gain_db());
        m.compressor_gr.set(st.comp_gr);
        m.noise_reduction_db.set(st.nr_db);
        m.guard_gr.set(st.guard_gr);
        m.hum_hz.set(self.chain.noise.hum_hz());
        m.room_t60.set(self.chain.noise.room_t60());
        m.multiband_gr.set(st.mb_gr);
        m.limiter_gr.set(st.lim_gr);
        m.pop_gr.set(st.pop_gr);
        m.dynamic_eq_gr.set(st.dyn_gr);
        m.opto_gr.set(st.opto_gr);
        m.master_gr.set(st.master_gr);
        m.deess_gr.set(st.deess_gr);
        m.clip_gr.set(st.clip_gr);
        m.master_gain_db.set(self.chain.auto_master.gain_db);
        m.voice_hz.set(self.chain.smart.f0());
        m.mic_kind.set(self.chain.smart.mic().index() as f32);
        m.resonance_hz.set(if self.chain.resonance.learned() { self.chain.resonance.worst_hz } else { -1.0 });
        m.resonance_db.set(self.chain.resonance.worst_db);
        let tone = &self.chain.auto_tone;
        m.tone_active.set(if tone.is_measuring() { 1.0 } else { 0.0 });
        let (detected, target, key) = self.rack.tune().unwrap_or((0.0, 0.0, -1.0));
        m.tune_detected.set(detected);
        m.tune_target.set(target);
        m.tune_key.set(key);
        for i in 0..4 {
            m.tone_detected[i].set(tone.detected_db(i));
            m.tone_correction[i].set(tone.corrections_db[i]);
        }
    }
}
