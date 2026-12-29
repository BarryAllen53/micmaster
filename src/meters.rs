use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }

    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

pub struct Meters {
    pub input_db: AtomicF32,
    pub output_db: AtomicF32,
    pub vad: AtomicF32,
    pub gate_open: AtomicF32,
    pub breath: AtomicF32,
    pub leveler_db: AtomicF32,
    pub compressor_gr: AtomicF32,
    pub noise_reduction_db: AtomicF32,
    pub hum_hz: AtomicF32,
    pub guard_gr: AtomicF32,
    pub multiband_gr: AtomicF32,
    pub limiter_gr: AtomicF32,
    pub buffer_ms: AtomicF32,
    pub pop_gr: AtomicF32,
    pub dynamic_eq_gr: AtomicF32,
    pub opto_gr: AtomicF32,
    pub master_gr: AtomicF32,
    pub deess_gr: AtomicF32,
    pub clip_gr: AtomicF32,
    pub master_gain_db: AtomicF32,
    pub voice_hz: AtomicF32,
    pub mic_kind: AtomicF32,
    pub resonance_hz: AtomicF32,
    pub resonance_db: AtomicF32,
    pub tone_detected: [AtomicF32; 4],
    pub tone_correction: [AtomicF32; 4],
    pub tone_active: AtomicF32,
    pub tune_detected: AtomicF32,
    pub tune_target: AtomicF32,
    pub tune_key: AtomicF32,
    pub room_t60: AtomicF32,
    pub xruns: AtomicU64,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            input_db: AtomicF32::new(-120.0),
            output_db: AtomicF32::new(-120.0),
            vad: AtomicF32::new(0.0),
            gate_open: AtomicF32::new(0.0),
            breath: AtomicF32::new(0.0),
            leveler_db: AtomicF32::new(0.0),
            compressor_gr: AtomicF32::new(0.0),
            noise_reduction_db: AtomicF32::new(0.0),
            hum_hz: AtomicF32::new(0.0),
            guard_gr: AtomicF32::new(0.0),
            multiband_gr: AtomicF32::new(0.0),
            limiter_gr: AtomicF32::new(0.0),
            buffer_ms: AtomicF32::new(0.0),
            pop_gr: AtomicF32::new(0.0),
            dynamic_eq_gr: AtomicF32::new(0.0),
            opto_gr: AtomicF32::new(0.0),
            master_gr: AtomicF32::new(0.0),
            deess_gr: AtomicF32::new(0.0),
            clip_gr: AtomicF32::new(0.0),
            master_gain_db: AtomicF32::new(0.0),
            voice_hz: AtomicF32::new(0.0),
            mic_kind: AtomicF32::new(0.0),
            resonance_hz: AtomicF32::new(0.0),
            resonance_db: AtomicF32::new(0.0),
            tone_detected: std::array::from_fn(|_| AtomicF32::new(0.0)),
            tone_correction: std::array::from_fn(|_| AtomicF32::new(0.0)),
            tone_active: AtomicF32::new(0.0),
            tune_detected: AtomicF32::new(0.0),
            tune_target: AtomicF32::new(0.0),
            tune_key: AtomicF32::new(-1.0),
            room_t60: AtomicF32::new(0.0),
            xruns: AtomicU64::new(0),
        }
    }
}
