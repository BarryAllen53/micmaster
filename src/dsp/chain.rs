use super::autotone::AutoTone;
use super::breath::BreathReducer;
use super::dynamics::{Compressor, Gate, Leveler, Limiter};
use super::dyneq::DynamicEq;
use super::exciter::Exciter;
use super::filters::{Biquad, Equalizer};
use super::multiband::Multiband;
use super::noiseguard::NoiseGuard;
use super::noisereduction::NoiseReducer;
use super::opto::OptoCompressor;
use super::popfilter::PopFilter;
use super::saturation::Saturator;
use super::{db_to_lin, lin_to_db};
use crate::config::Config;
use crate::meters::Meters;
use nnnoiseless::DenoiseState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const FRAME: usize = DenoiseState::FRAME_SIZE;
pub const RATE: f32 = 48000.0;
const PCM_SCALE: f32 = 32768.0;
const RETIRED_CAPACITY: usize = 16;
const LOOKAHEAD_FRAMES: usize = 3;

pub struct FrontSettings {
    input_gain: f32,
    high_pass: Option<[Biquad; 2]>,
    denoise_enabled: bool,
}

impl FrontSettings {
    pub fn new(cfg: &Config) -> Self {
        let f = cfg.high_pass.freq;
        Self {
            input_gain: db_to_lin(cfg.input_gain_db),
            high_pass: cfg.high_pass.enabled.then(|| [Biquad::highpass(RATE, f, 0.541), Biquad::highpass(RATE, f, 1.307)]),
            denoise_enabled: cfg.noise_suppression.enabled,
        }
    }
}

struct Front {
    settings: FrontSettings,
    denoise: Box<DenoiseState<'static>>,
    pcm_in: [f32; FRAME],
    pcm_out: [f32; FRAME],
}

impl Front {
    fn apply(&mut self, next: FrontSettings) {
        let high_pass = match (&self.settings.high_pass, next.high_pass) {
            (Some([a, b]), Some([na, nb])) => Some([a.retuned(&na), b.retuned(&nb)]),
            (_, other) => other,
        };
        self.settings = FrontSettings { high_pass, ..next };
    }

    fn process(&mut self, frame: &mut [f32; FRAME]) -> f32 {
        let s = &mut self.settings;
        for (v, pcm) in frame.iter_mut().zip(self.pcm_in.iter_mut()) {
            let mut x = *v * s.input_gain;
            if let Some([a, b]) = &mut s.high_pass {
                x = b.process(a.process(x));
            }
            *v = x;
            *pcm = x * PCM_SCALE;
        }
        let vad = self.denoise.process_frame(&mut self.pcm_out, &self.pcm_in);
        if s.denoise_enabled {
            for (v, d) in frame.iter_mut().zip(self.pcm_out.iter()) {
                *v = d / PCM_SCALE;
            }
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
    breath_active: bool,
}

#[derive(Clone)]
struct Lookahead {
    frames: [[f32; FRAME]; LOOKAHEAD_FRAMES],
    vads: [f32; LOOKAHEAD_FRAMES],
    pos: usize,
}

impl Lookahead {
    fn new() -> Self {
        Self { frames: [[0.0; FRAME]; LOOKAHEAD_FRAMES], vads: [0.0; LOOKAHEAD_FRAMES], pos: 0 }
    }

    fn push(&mut self, frame: &mut [f32; FRAME], vad: f32) -> f32 {
        let ahead = self.vads.iter().fold(vad, |a, v| a.max(*v));
        std::mem::swap(frame, &mut self.frames[self.pos]);
        self.vads[self.pos] = vad;
        self.pos = (self.pos + 1) % LOOKAHEAD_FRAMES;
        ahead
    }
}

pub struct Chain {
    output_gain: f32,
    lookahead: Lookahead,
    noise: NoiseReducer,
    pop: PopFilter,
    gate: Gate,
    breath: BreathReducer,
    leveler: Leveler,
    eq_corrective: Equalizer,
    auto_tone: AutoTone,
    dynamic_eq: DynamicEq,
    compressor: Compressor,
    opto: OptoCompressor,
    eq_tone: Equalizer,
    multiband: Multiband,
    exciter: Exciter,
    saturator: Saturator,
    eq_master: Equalizer,
    master_multiband: Multiband,
    guard: NoiseGuard,
    limiter: Limiter,
}

impl Chain {
    pub fn new(cfg: &Config) -> Self {
        let fs = RATE;
        Self {
            output_gain: db_to_lin(cfg.output_gain_db),
            lookahead: Lookahead::new(),
            noise: NoiseReducer::new(fs, &cfg.noise_reduction),
            pop: PopFilter::new(fs, &cfg.pop_filter),
            gate: Gate::new(fs, &cfg.gate),
            breath: BreathReducer::new(fs, &cfg.breath),
            leveler: Leveler::new(fs, &cfg.leveler),
            eq_corrective: Equalizer::new(fs, &cfg.eq_corrective),
            auto_tone: AutoTone::new(fs, &cfg.auto_tone),
            dynamic_eq: DynamicEq::new(fs, &cfg.dynamic_eq),
            compressor: Compressor::new(fs, &cfg.compressor),
            opto: OptoCompressor::new(fs, &cfg.opto),
            eq_tone: Equalizer::new(fs, &cfg.eq_tone),
            multiband: Multiband::new(fs, &cfg.multiband),
            exciter: Exciter::new(fs, &cfg.exciter),
            saturator: Saturator::new(fs, &cfg.saturation),
            eq_master: Equalizer::new(fs, &cfg.eq_master),
            master_multiband: Multiband::mastering(fs, &cfg.master_multiband),
            guard: NoiseGuard::new(fs, &cfg.noise_guard),
            limiter: Limiter::new(fs, &cfg.limiter),
        }
    }

    fn adopt_state(&mut self, old: &Chain) {
        self.lookahead = old.lookahead.clone();
        self.noise.adopt(&old.noise);
        self.gate.adopt(&old.gate);
        self.guard.adopt(&old.guard);
        self.leveler.adopt(&old.leveler);
        self.auto_tone.adopt(&old.auto_tone);
    }

    fn process(&mut self, frame: &mut [f32; FRAME], vad: f32) -> Stats {
        let mut st = Stats::default();
        self.auto_tone.update();
        let vad = self.lookahead.push(frame, vad);
        for s in frame.iter_mut() {
            let mut v = self.noise.process(*s, vad);
            v = self.pop.process(v);
            st.pop_gr = st.pop_gr.max(self.pop.gain_reduction_db);
            v = self.gate.process(v, vad);
            v = self.breath.process(v, self.gate.silence_samples);
            st.breath_active |= self.breath.active;
            v = self.leveler.process(v, self.gate.open && vad > 0.8);
            v = self.eq_corrective.process(v);
            v = self.auto_tone.process(v, self.gate.open && vad > 0.6);
            v = self.dynamic_eq.process(v);
            st.dyn_gr = st.dyn_gr.max(self.dynamic_eq.max_reduction_db);
            v = self.compressor.process(v);
            st.comp_gr = st.comp_gr.max(self.compressor.gain_reduction_db);
            v = self.opto.process(v);
            st.opto_gr = st.opto_gr.max(self.opto.gain_reduction_db);
            v = self.eq_tone.process(v);
            v = self.multiband.process(v);
            st.mb_gr = st.mb_gr.max(self.multiband.max_reduction_db());
            v = self.exciter.process(v);
            v = self.saturator.process(v);
            v = self.eq_master.process(v);
            v = self.master_multiband.process(v);
            st.master_gr = st.master_gr.max(self.master_multiband.max_reduction_db());
            v = self.guard.process(v, self.gate.open, vad > 0.5);
            st.guard_gr = st.guard_gr.max(self.guard.reduction_db);
            v = self.limiter.process(v * self.output_gain);
            st.lim_gr = st.lim_gr.max(self.limiter.gain_reduction_db);
            let v = if v.is_finite() { v } else { 0.0 };
            st.out_peak = st.out_peak.max(v.abs());
            *s = v;
        }
        st.nr_db = self.noise.reduction_db();
        st
    }
}

pub struct UpdateSlot {
    pending: Option<(FrontSettings, Box<Chain>)>,
    retired: Vec<Chain>,
}

pub type SharedUpdates = Arc<Mutex<UpdateSlot>>;

pub fn new_update_slot() -> SharedUpdates {
    Arc::new(Mutex::new(UpdateSlot { pending: None, retired: Vec::with_capacity(RETIRED_CAPACITY) }))
}

pub fn submit_update(slot: &SharedUpdates, cfg: &Config) {
    let next = (FrontSettings::new(cfg), Box::new(Chain::new(cfg)));
    let _garbage = {
        let mut s = slot.lock().unwrap_or_else(|e| e.into_inner());
        let stale = s.pending.replace(next);
        let retired = std::mem::replace(&mut s.retired, Vec::with_capacity(RETIRED_CAPACITY));
        (stale, retired)
    };
}

pub struct Processor {
    front: Front,
    chain: Box<Chain>,
    fading: Option<Box<Chain>>,
    finished: Option<Box<Chain>>,
    raw: [f32; FRAME],
    old_out: [f32; FRAME],
    updates: SharedUpdates,
    meters: Arc<Meters>,
    bypass: Arc<AtomicBool>,
}

impl Processor {
    pub fn new(cfg: &Config, updates: SharedUpdates, meters: Arc<Meters>, bypass: Arc<AtomicBool>) -> Self {
        Self {
            front: Front { settings: FrontSettings::new(cfg), denoise: DenoiseState::new(), pcm_in: [0.0; FRAME], pcm_out: [0.0; FRAME] },
            chain: Box::new(Chain::new(cfg)),
            fading: None,
            finished: None,
            raw: [0.0; FRAME],
            old_out: [0.0; FRAME],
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
        if self.fading.is_none() && self.finished.is_none() {
            if let Some((front, mut chain)) = slot.pending.take() {
                self.front.apply(front);
                chain.adopt_state(&self.chain);
                self.fading = Some(std::mem::replace(&mut self.chain, chain));
            }
        }
    }

    pub fn process(&mut self, frame: &mut [f32; FRAME]) {
        self.poll_updates();
        self.raw.copy_from_slice(frame);
        let in_peak = frame.iter().fold(0f32, |a, v| a.max(v.abs()));
        let vad = self.front.process(frame);

        let mut st = match self.fading.as_mut() {
            Some(old) => {
                self.old_out.copy_from_slice(frame);
                old.process(&mut self.old_out, vad);
                let st = self.chain.process(frame, vad);
                for (i, (v, o)) in frame.iter_mut().zip(self.old_out.iter()).enumerate() {
                    let t = (i as f32 + 0.5) / FRAME as f32;
                    *v = o + (*v - o) * t;
                }
                self.finished = self.fading.take();
                st
            }
            None => self.chain.process(frame, vad),
        };

        if self.bypass.load(Ordering::Relaxed) {
            frame.copy_from_slice(&self.raw);
            st.out_peak = in_peak;
        }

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
        m.multiband_gr.set(st.mb_gr);
        m.limiter_gr.set(st.lim_gr);
        m.pop_gr.set(st.pop_gr);
        m.dynamic_eq_gr.set(st.dyn_gr);
        m.opto_gr.set(st.opto_gr);
        m.master_gr.set(st.master_gr);
        let tone = &self.chain.auto_tone;
        m.tone_active.set(if tone.is_measuring() { 1.0 } else { 0.0 });
        for i in 0..4 {
            m.tone_detected[i].set(tone.detected_db(i));
            m.tone_correction[i].set(tone.corrections_db[i]);
        }
    }
}
