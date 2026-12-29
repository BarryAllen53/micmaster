pub mod autotone;
pub mod breath;
pub mod chain;
pub mod clipper;
pub mod crossover;
pub mod deesser;
pub mod dynamics;
pub mod dyneq;
pub mod exciter;
pub mod fft;
pub mod filters;
pub mod fx;
pub mod leveler;
pub mod limiter;
pub mod master;
pub mod multiband;
pub mod noiseguard;
pub mod noisereduction;
pub mod opto;
pub mod output;
pub mod pitch;
pub mod popfilter;
pub mod resampler;
pub mod resonance;
pub mod saturation;
pub mod shaper;
pub mod smart;

const DB_PER_OCTAVE: f32 = 6.020_6;

#[cfg(target_arch = "x86_64")]
pub fn flush_denormals() {
    const FLUSH_AND_ZERO: u32 = 0x8040;
    let mut state = 0u32;
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut state, options(nostack, preserves_flags));
        state |= FLUSH_AND_ZERO;
        std::arch::asm!("ldmxcsr [{}]", in(reg) &state, options(nostack, preserves_flags, readonly));
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub fn flush_denormals() {}

#[inline]
pub fn fast_log2(x: f32) -> f32 {
    let bits = x.max(1e-30).to_bits();
    let exponent = ((bits >> 23) & 0xff) as i32 - 127;
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    let series = t * (2.0 + t2 * (2.0 / 3.0 + t2 * (0.4 + t2 * (2.0 / 7.0 + t2 * (2.0 / 9.0)))));
    exponent as f32 + series * std::f32::consts::LOG2_E
}

#[inline]
pub fn fast_exp2(x: f32) -> f32 {
    let x = x.clamp(-126.0, 126.0);
    let i = x.floor();
    let f = x - i;
    let p = 1.0 + f * (std::f32::consts::LN_2 + f * (0.240_226_5 + f * (0.055_504_1 + f * (0.009_618_1 + f * (0.001_333_6 + f * 0.000_154_0)))));
    f32::from_bits(((i as i32 + 127) as u32) << 23) * p
}

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    fast_exp2(db / DB_PER_OCTAVE)
}

#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    DB_PER_OCTAVE * fast_log2(x.max(1e-9))
}

#[inline]
pub fn pow_to_db(power: f32) -> f32 {
    0.5 * DB_PER_OCTAVE * fast_log2(power.max(1e-12))
}

#[inline]
pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |a, v| a.max(v.abs()))
}

#[inline]
pub fn power(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |a, v| a.max(v * v))
}

#[inline]
pub fn mean(x: &[f32]) -> f32 {
    x.iter().sum::<f32>() / x.len().max(1) as f32
}

#[inline]
pub fn scale(x: &mut [f32], g: f32) {
    x.iter_mut().for_each(|v| *v *= g);
}

#[inline]
pub fn time_coef(fs: f32, ms: f32) -> f32 {
    if ms <= 0.0 {
        0.0
    } else {
        (-1.0 / (ms * 0.001 * fs)).exp()
    }
}
