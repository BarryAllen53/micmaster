use crate::params::limit_to_ranges;
use crate::recorder::MAX_KBPS;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

const MAX_BANDS: usize = 16;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceRef {
    pub name: String,
    pub id: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EqKind {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct EqBand {
    pub enabled: bool,
    pub kind: EqKind,
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl Default for EqBand {
    fn default() -> Self {
        Self { enabled: true, kind: EqKind::Peak, freq: 1000.0, gain_db: 0.0, q: 1.0 }
    }
}

fn band(kind: EqKind, freq: f32, gain_db: f32, q: f32) -> EqBand {
    EqBand { enabled: true, kind, freq, gain_db, q }
}

fn spare(freq: f32) -> EqBand {
    EqBand { enabled: false, kind: EqKind::Peak, freq, gain_db: 0.0, q: 1.0 }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct HighPassCfg {
    pub enabled: bool,
    pub freq: f32,
}

impl Default for HighPassCfg {
    fn default() -> Self {
        Self { enabled: true, freq: 80.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct NoiseSuppressionCfg {
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct NoiseReductionCfg {
    pub enabled: bool,
    pub noise_reduction_db: f32,
    pub reverb_reduction: f32,
    pub hum_removal: bool,
}

impl Default for NoiseReductionCfg {
    fn default() -> Self {
        Self { enabled: true, noise_reduction_db: 18.0, reverb_reduction: 0.5, hum_removal: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct NoiseGuardCfg {
    pub enabled: bool,
    pub margin_db: f32,
    pub max_reduction_db: f32,
}

impl Default for NoiseGuardCfg {
    fn default() -> Self {
        Self { enabled: true, margin_db: 10.0, max_reduction_db: 15.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct GateCfg {
    pub enabled: bool,
    pub threshold_db: f32,
    pub hysteresis_db: f32,
    pub range_db: f32,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub release_ms: f32,
    pub use_voice_detection: bool,
    pub ignore_quieter_db: f32,
}

impl Default for GateCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_db: -52.0,
            hysteresis_db: 6.0,
            range_db: -90.0,
            attack_ms: 1.0,
            hold_ms: 180.0,
            release_ms: 40.0,
            use_voice_detection: true,
            ignore_quieter_db: 18.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BreathCfg {
    pub enabled: bool,
    pub reduction_db: f32,
    pub sensitivity: f32,
}

impl Default for BreathCfg {
    fn default() -> Self {
        Self { enabled: true, reduction_db: 30.0, sensitivity: 0.5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LevelerCfg {
    pub enabled: bool,
    pub target_db: f32,
    pub max_boost_db: f32,
    pub max_cut_db: f32,
    pub speed_ms: f32,
}

impl Default for RecordingCfg {
    fn default() -> Self {
        Self { bitrate_kbps: MAX_KBPS }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RecordingCfg {
    pub bitrate_kbps: f32,
}

impl Default for LevelerCfg {
    fn default() -> Self {
        Self { enabled: true, target_db: -20.0, max_boost_db: 18.0, max_cut_db: 12.0, speed_ms: 1500.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct CompressorCfg {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
}

impl Default for CompressorCfg {
    fn default() -> Self {
        Self { enabled: true, threshold_db: -14.0, ratio: 3.0, knee_db: 6.0, attack_ms: 5.0, release_ms: 120.0, makeup_db: 2.0 }
    }
}

fn comp(threshold_db: f32, ratio: f32, attack_ms: f32, release_ms: f32, makeup_db: f32) -> CompressorCfg {
    CompressorCfg { enabled: true, threshold_db, ratio, knee_db: 6.0, attack_ms, release_ms, makeup_db }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct MultibandCfg {
    pub enabled: bool,
    pub low_crossover: f32,
    pub high_crossover: f32,
    pub low: CompressorCfg,
    pub mid: CompressorCfg,
    pub high: CompressorCfg,
}

impl Default for MultibandCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            low_crossover: 220.0,
            high_crossover: 3800.0,
            low: comp(-26.0, 3.0, 15.0, 160.0, 1.5),
            mid: comp(-22.0, 2.0, 8.0, 120.0, 1.0),
            high: comp(-28.0, 3.0, 3.0, 80.0, 1.0),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PopFilterCfg {
    pub enabled: bool,
    pub frequency: f32,
    pub sensitivity_db: f32,
    pub max_reduction_db: f32,
}

impl Default for PopFilterCfg {
    fn default() -> Self {
        Self { enabled: true, frequency: 180.0, sensitivity_db: 8.0, max_reduction_db: 18.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AutoToneCfg {
    pub enabled: bool,
    pub strength: f32,
    pub max_correction_db: f32,
    pub speed_ms: f32,
    pub bass_db: f32,
    pub warmth_db: f32,
    pub presence_db: f32,
    pub air_db: f32,
}

impl Default for AutoToneCfg {
    fn default() -> Self {
        Self { enabled: true, strength: 0.6, max_correction_db: 6.0, speed_ms: 1200.0, bass_db: 0.0, warmth_db: 0.0, presence_db: 0.0, air_db: 0.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DynBand {
    pub enabled: bool,
    pub frequency: f32,
    pub q: f32,
    pub threshold_db: f32,
    pub ratio: f32,
    pub max_reduction_db: f32,
}

impl Default for DynBand {
    fn default() -> Self {
        Self { enabled: true, frequency: 1000.0, q: 1.0, threshold_db: -8.0, ratio: 3.0, max_reduction_db: 6.0 }
    }
}

fn dyn_band(frequency: f32, q: f32, threshold_db: f32, ratio: f32, max_reduction_db: f32) -> DynBand {
    DynBand { enabled: true, frequency, q, threshold_db, ratio, max_reduction_db }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DynamicEqCfg {
    pub enabled: bool,
    pub bands: Vec<DynBand>,
}

impl Default for DynamicEqCfg {
    fn default() -> Self {
        Self { enabled: true, bands: vec![dyn_band(120.0, 1.0, -3.5, 3.0, 6.0), dyn_band(350.0, 1.2, -2.0, 2.5, 5.0), dyn_band(3200.0, 1.5, -5.0, 3.0, 6.0)] }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct OptoCfg {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub mix: f32,
    pub makeup_db: f32,
}

impl Default for OptoCfg {
    fn default() -> Self {
        Self { enabled: true, threshold_db: -24.0, ratio: 3.0, attack_ms: 10.0, release_ms: 80.0, mix: 0.7, makeup_db: 2.5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ExciterCfg {
    pub enabled: bool,
    pub frequency: f32,
    pub drive: f32,
    pub mix: f32,
}

impl Default for ExciterCfg {
    fn default() -> Self {
        Self { enabled: true, frequency: 3500.0, drive: 3.0, mix: 0.12 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct MasterMultibandCfg {
    pub enabled: bool,
    pub crossover_low: f32,
    pub crossover_mid: f32,
    pub crossover_high: f32,
    pub low: CompressorCfg,
    pub low_mid: CompressorCfg,
    pub high_mid: CompressorCfg,
    pub high: CompressorCfg,
}

impl Default for MasterMultibandCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            crossover_low: 120.0,
            crossover_mid: 1000.0,
            crossover_high: 5000.0,
            low: comp(-22.0, 2.0, 20.0, 200.0, 0.5),
            low_mid: comp(-20.0, 1.6, 15.0, 150.0, 0.5),
            high_mid: comp(-22.0, 1.8, 8.0, 120.0, 0.5),
            high: comp(-26.0, 2.0, 5.0, 100.0, 0.5),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct SaturationCfg {
    pub enabled: bool,
    pub drive: f32,
    pub mix: f32,
}

impl Default for SaturationCfg {
    fn default() -> Self {
        Self { enabled: true, drive: 2.5, mix: 0.18 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LimiterCfg {
    pub enabled: bool,
    pub ceiling_db: f32,
    pub lookahead_ms: f32,
    pub release_ms: f32,
    pub true_peak: bool,
}

impl Default for LimiterCfg {
    fn default() -> Self {
        Self { enabled: true, ceiling_db: -1.0, lookahead_ms: 2.0, release_ms: 60.0, true_peak: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ClipperCfg {
    pub enabled: bool,
    pub ceiling_db: f32,
    pub softness: f32,
}

impl Default for ClipperCfg {
    fn default() -> Self {
        Self { enabled: true, ceiling_db: -2.0, softness: 0.3 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DeEsserCfg {
    pub enabled: bool,
    pub frequency: f32,
    pub threshold_db: f32,
    pub max_reduction_db: f32,
    pub follow_voice: bool,
}

impl Default for DeEsserCfg {
    fn default() -> Self {
        Self { enabled: true, frequency: 6800.0, threshold_db: -9.0, max_reduction_db: 9.0, follow_voice: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ResonanceCfg {
    pub enabled: bool,
    pub sensitivity_db: f32,
    pub depth: f32,
    pub max_reduction_db: f32,
    pub low_hz: f32,
    pub high_hz: f32,
}

impl Default for ResonanceCfg {
    fn default() -> Self {
        Self { enabled: true, sensitivity_db: 4.0, depth: 0.7, max_reduction_db: 8.0, low_hz: 180.0, high_hz: 14000.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct SmartMixCfg {
    pub enabled: bool,
    pub strength: f32,
    pub mic_type: u8,
    pub follow_register: bool,
    pub follow_mic: bool,
}

impl Default for SmartMixCfg {
    fn default() -> Self {
        Self { enabled: true, strength: 0.8, mic_type: 0, follow_register: true, follow_mic: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AutoMasterCfg {
    pub enabled: bool,
    pub target_db: f32,
    pub max_gain_db: f32,
    pub tone_follow: f32,
    pub speed_ms: f32,
}

impl Default for AutoMasterCfg {
    fn default() -> Self {
        Self { enabled: true, target_db: -19.0, max_gain_db: 6.0, tone_follow: 0.7, speed_ms: 2500.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AutotuneCfg {
    pub enabled: bool,
    pub key: u8,
    pub scale: u8,
    pub strength: f32,
    pub retune_ms: f32,
    pub humanize: f32,
    pub flex_tune_cents: f32,
    pub natural_vibrato: f32,
    pub transpose: f32,
    pub voice: u8,
    pub reference_hz: f32,
    pub vibrato_rate_hz: f32,
    pub vibrato_cents: f32,
    pub formant: f32,
    pub custom_notes: u16,
    pub tonic_cents: f32,
    pub glide_keep: f32,
}

impl Default for AutotuneCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            key: 0,
            scale: 0,
            strength: 1.0,
            retune_ms: 35.0,
            humanize: 0.25,
            flex_tune_cents: 0.0,
            natural_vibrato: 1.0,
            transpose: 0.0,
            voice: 0,
            reference_hz: 440.0,
            vibrato_rate_hz: 5.5,
            vibrato_cents: 0.0,
            formant: 0.0,
            custom_notes: 0b1010_1011_0101,
            tonic_cents: 0.0,
            glide_keep: 0.8,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct NoteTuneCfg {
    pub enabled: bool,
    pub key: u8,
    pub scale: u8,
    pub custom_notes: u16,
    pub tonic_cents: f32,
    pub reference_hz: f32,
    pub voice: u8,
    pub pitch_center: f32,
    pub pitch_drift: f32,
    pub vibrato: f32,
    pub transition_ms: f32,
    pub lookahead_ms: f32,
    pub formant: f32,
    pub transpose: f32,
}

impl Default for NoteTuneCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            key: 12,
            scale: 1,
            custom_notes: 0b1010_1011_0101,
            tonic_cents: 0.0,
            reference_hz: 440.0,
            voice: 0,
            pitch_center: 1.0,
            pitch_drift: 0.3,
            vibrato: 1.0,
            transition_ms: 70.0,
            lookahead_ms: 120.0,
            formant: 0.0,
            transpose: 0.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PitchCfg {
    pub enabled: bool,
    pub semitones: f32,
    pub formant: f32,
}

impl Default for PitchCfg {
    fn default() -> Self {
        Self { enabled: false, semitones: 4.0, formant: 0.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BassCfg {
    pub enabled: bool,
    pub level_db: f32,
    pub frequency: f32,
    pub harmonics: f32,
}

impl Default for BassCfg {
    fn default() -> Self {
        Self { enabled: false, level_db: 8.0, frequency: 110.0, harmonics: 0.25 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RobotCfg {
    pub enabled: bool,
    pub carrier_hz: f32,
    pub depth: f32,
    pub metallic: f32,
    pub mix: f32,
}

impl Default for RobotCfg {
    fn default() -> Self {
        Self { enabled: false, carrier_hz: 55.0, depth: 0.6, metallic: 0.35, mix: 1.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct VocoderCfg {
    pub enabled: bool,
    pub carrier: u8,
    pub key: u8,
    pub octave: f32,
    pub clarity: f32,
    pub mix: f32,
    pub level_db: f32,
}

impl Default for VocoderCfg {
    fn default() -> Self {
        Self { enabled: false, carrier: 0, key: 0, octave: 3.0, clarity: 0.4, mix: 1.0, level_db: 0.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct SpatialCfg {
    pub enabled: bool,
    pub period_s: f32,
    pub direction: u8,
    pub depth: f32,
    pub front_back: f32,
}

impl Default for SpatialCfg {
    fn default() -> Self {
        Self { enabled: false, period_s: 8.0, direction: 0, depth: 1.0, front_back: 0.6 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct EchoCfg {
    pub enabled: bool,
    pub time_ms: f32,
    pub feedback: f32,
    pub tone_hz: f32,
    pub mix: f32,
    pub ping_pong: bool,
}

impl Default for EchoCfg {
    fn default() -> Self {
        Self { enabled: false, time_ms: 320.0, feedback: 0.35, tone_hz: 5000.0, mix: 0.3, ping_pong: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ChorusCfg {
    pub enabled: bool,
    pub rate_hz: f32,
    pub depth_ms: f32,
    pub mix: f32,
}

impl Default for ChorusCfg {
    fn default() -> Self {
        Self { enabled: false, rate_hz: 0.8, depth_ms: 3.0, mix: 0.5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TelephoneCfg {
    pub enabled: bool,
    pub style: u8,
    pub drive: f32,
    pub mix: f32,
}

impl Default for TelephoneCfg {
    fn default() -> Self {
        Self { enabled: false, style: 0, drive: 0.3, mix: 1.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct FlangerCfg {
    pub enabled: bool,
    pub rate_hz: f32,
    pub depth_ms: f32,
    pub feedback: f32,
    pub mix: f32,
}

impl Default for FlangerCfg {
    fn default() -> Self {
        Self { enabled: false, rate_hz: 0.25, depth_ms: 2.5, feedback: 0.5, mix: 0.5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PhaserCfg {
    pub enabled: bool,
    pub rate_hz: f32,
    pub depth: f32,
    pub feedback: f32,
    pub mix: f32,
}

impl Default for PhaserCfg {
    fn default() -> Self {
        Self { enabled: false, rate_hz: 0.4, depth: 0.8, feedback: 0.5, mix: 0.5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TremoloCfg {
    pub enabled: bool,
    pub rate_hz: f32,
    pub depth: f32,
}

impl Default for TremoloCfg {
    fn default() -> Self {
        Self { enabled: false, rate_hz: 5.0, depth: 0.6 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct VibratoCfg {
    pub enabled: bool,
    pub rate_hz: f32,
    pub depth_cents: f32,
}

impl Default for VibratoCfg {
    fn default() -> Self {
        Self { enabled: false, rate_hz: 5.5, depth_cents: 35.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct OverdriveCfg {
    pub enabled: bool,
    pub drive: f32,
    pub tone_hz: f32,
    pub level_db: f32,
    pub mix: f32,
}

impl Default for OverdriveCfg {
    fn default() -> Self {
        Self { enabled: false, drive: 0.5, tone_hz: 4500.0, level_db: -6.0, mix: 1.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BitcrusherCfg {
    pub enabled: bool,
    pub bits: f32,
    pub rate_hz: f32,
    pub mix: f32,
}

impl Default for BitcrusherCfg {
    fn default() -> Self {
        Self { enabled: false, bits: 8.0, rate_hz: 8000.0, mix: 1.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TapeCfg {
    pub enabled: bool,
    pub saturation: f32,
    pub wobble: f32,
    pub tone_hz: f32,
}

impl Default for TapeCfg {
    fn default() -> Self {
        Self { enabled: false, saturation: 0.4, wobble: 0.3, tone_hz: 7500.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct HarmonizerCfg {
    pub enabled: bool,
    pub first: f32,
    pub second: f32,
    pub level: f32,
}

impl Default for HarmonizerCfg {
    fn default() -> Self {
        Self { enabled: false, first: 4.0, second: 7.0, level: 0.5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct OctaverCfg {
    pub enabled: bool,
    pub down: f32,
    pub up: f32,
    pub dry: f32,
}

impl Default for OctaverCfg {
    fn default() -> Self {
        Self { enabled: false, down: 0.6, up: 0.0, dry: 1.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct UnderwaterCfg {
    pub enabled: bool,
    pub muffle_hz: f32,
    pub wobble: f32,
    pub mix: f32,
}

impl Default for UnderwaterCfg {
    fn default() -> Self {
        Self { enabled: false, muffle_hz: 800.0, wobble: 0.6, mix: 1.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TranceGateCfg {
    pub enabled: bool,
    pub pattern: u8,
    pub rate_hz: f32,
    pub depth: f32,
    pub smooth: f32,
}

impl Default for TranceGateCfg {
    fn default() -> Self {
        Self { enabled: false, pattern: 0, rate_hz: 8.0, depth: 1.0, smooth: 0.3 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AutoWahCfg {
    pub enabled: bool,
    pub sensitivity: f32,
    pub low_hz: f32,
    pub high_hz: f32,
    pub resonance: f32,
    pub mix: f32,
}

impl Default for AutoWahCfg {
    fn default() -> Self {
        Self { enabled: false, sensitivity: 0.6, low_hz: 350.0, high_hz: 2800.0, resonance: 0.6, mix: 0.8 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AutoPanCfg {
    pub enabled: bool,
    pub rate_hz: f32,
    pub depth: f32,
}

impl Default for AutoPanCfg {
    fn default() -> Self {
        Self { enabled: false, rate_hz: 0.5, depth: 0.8 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct DoublerCfg {
    pub enabled: bool,
    pub spread_ms: f32,
    pub detune: f32,
    pub mix: f32,
}

impl Default for DoublerCfg {
    fn default() -> Self {
        Self { enabled: false, spread_ms: 22.0, detune: 0.5, mix: 0.5 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ReverbCfg {
    pub enabled: bool,
    pub mix: f32,
    pub decay_s: f32,
    pub size: f32,
    pub damping_hz: f32,
    pub predelay_ms: f32,
}

impl Default for ReverbCfg {
    fn default() -> Self {
        Self { enabled: false, mix: 0.25, decay_s: 2.0, size: 1.0, damping_hz: 6000.0, predelay_ms: 20.0 }
    }
}

pub const REVERB_PRESETS: [(&str, f32, f32, f32, f32, f32); 14] = [
    ("Vocal reverb", 1.4, 0.8, 7000.0, 20.0, 0.25),
    ("Small room", 0.5, 0.45, 5500.0, 4.0, 0.22),
    ("Bathroom", 0.9, 0.35, 9000.0, 2.0, 0.3),
    ("Bright plate", 2.0, 1.0, 11000.0, 10.0, 0.2),
    ("Concert hall", 2.8, 1.6, 6000.0, 30.0, 0.25),
    ("Cathedral", 6.0, 2.4, 4500.0, 45.0, 0.28),
    ("Cave", 4.5, 2.0, 3000.0, 60.0, 0.35),
    ("Canyon", 3.5, 3.0, 5000.0, 90.0, 0.3),
    ("Spring", 1.8, 0.6, 3800.0, 6.0, 0.28),
    ("Stadium", 3.8, 3.0, 4200.0, 110.0, 0.3),
    ("Garage", 1.2, 0.7, 6500.0, 5.0, 0.25),
    ("Vintage plate", 2.4, 1.1, 5500.0, 15.0, 0.22),
    ("Tunnel", 5.0, 2.2, 3500.0, 40.0, 0.3),
    ("Warehouse", 3.2, 2.6, 4800.0, 70.0, 0.28),
];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct FxCfg {
    pub autotune: AutotuneCfg,
    pub note_tune: NoteTuneCfg,
    pub pitch: PitchCfg,
    pub bass: BassCfg,
    pub robot: RobotCfg,
    pub vocoder: VocoderCfg,
    pub telephone: TelephoneCfg,
    pub spatial: SpatialCfg,
    pub chorus: ChorusCfg,
    pub echo: EchoCfg,
    pub flanger: FlangerCfg,
    pub phaser: PhaserCfg,
    pub tremolo: TremoloCfg,
    pub vibrato: VibratoCfg,
    pub overdrive: OverdriveCfg,
    pub bitcrusher: BitcrusherCfg,
    pub tape: TapeCfg,
    pub harmonizer: HarmonizerCfg,
    pub octaver: OctaverCfg,
    pub underwater: UnderwaterCfg,
    pub trance_gate: TranceGateCfg,
    pub auto_wah: AutoWahCfg,
    pub auto_pan: AutoPanCfg,
    pub doubler: DoublerCfg,
    pub duck: f32,
    pub reverbs: Vec<ReverbCfg>,
}

impl Default for FxCfg {
    fn default() -> Self {
        Self {
            autotune: AutotuneCfg::default(),
            note_tune: NoteTuneCfg::default(),
            pitch: PitchCfg::default(),
            bass: BassCfg::default(),
            robot: RobotCfg::default(),
            vocoder: VocoderCfg::default(),
            telephone: TelephoneCfg::default(),
            spatial: SpatialCfg::default(),
            chorus: ChorusCfg::default(),
            echo: EchoCfg::default(),
            flanger: FlangerCfg::default(),
            phaser: PhaserCfg::default(),
            tremolo: TremoloCfg::default(),
            vibrato: VibratoCfg::default(),
            overdrive: OverdriveCfg::default(),
            bitcrusher: BitcrusherCfg::default(),
            tape: TapeCfg::default(),
            harmonizer: HarmonizerCfg::default(),
            octaver: OctaverCfg::default(),
            underwater: UnderwaterCfg::default(),
            trance_gate: TranceGateCfg::default(),
            auto_wah: AutoWahCfg::default(),
            auto_pan: AutoPanCfg::default(),
            doubler: DoublerCfg::default(),
            duck: 0.4,
            reverbs: REVERB_PRESETS
                .iter()
                .map(|&(_, decay_s, size, damping_hz, predelay_ms, mix)| ReverbCfg { enabled: false, mix, decay_s, size, damping_hz, predelay_ms })
                .collect(),
        }
    }
}

impl FxCfg {
    pub fn reverbs_enabled(&self) -> impl Iterator<Item = (usize, &ReverbCfg)> {
        self.reverbs.iter().enumerate().filter(|(_, r)| r.enabled)
    }

    pub fn normalize(&mut self) {
        let defaults = FxCfg::default().reverbs;
        self.reverbs.truncate(defaults.len());
        let have = self.reverbs.len();
        self.reverbs.extend(defaults.into_iter().skip(have));
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChannelMode {
    #[default]
    Automatic,
    Mono,
    Stereo,
    Surround51,
    Surround71,
    Single(u8),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub recording: RecordingCfg,
    pub input_device: Option<DeviceRef>,
    pub output_device: Option<DeviceRef>,
    pub channels: ChannelMode,
    pub buffer_ms: f32,
    pub preset: String,
    pub input_gain_db: f32,
    pub high_pass: HighPassCfg,
    pub noise_suppression: NoiseSuppressionCfg,
    pub noise_reduction: NoiseReductionCfg,
    pub gate: GateCfg,
    pub pop_filter: PopFilterCfg,
    pub breath: BreathCfg,
    pub leveler: LevelerCfg,
    pub eq_corrective: Vec<EqBand>,
    pub auto_tone: AutoToneCfg,
    pub dynamic_eq: DynamicEqCfg,
    pub compressor: CompressorCfg,
    pub opto: OptoCfg,
    pub eq_tone: Vec<EqBand>,
    pub multiband: MultibandCfg,
    pub exciter: ExciterCfg,
    pub saturation: SaturationCfg,
    pub eq_master: Vec<EqBand>,
    pub master_multiband: MasterMultibandCfg,
    pub noise_guard: NoiseGuardCfg,
    pub smart_mix: SmartMixCfg,
    pub resonance: ResonanceCfg,
    pub de_esser: DeEsserCfg,
    pub auto_master: AutoMasterCfg,
    pub output_gain_db: f32,
    pub clipper: ClipperCfg,
    pub limiter: LimiterCfg,
    pub fx: FxCfg,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            recording: RecordingCfg::default(),
            input_device: None,
            output_device: None,
            channels: ChannelMode::Automatic,
            buffer_ms: 30.0,
            preset: String::new(),
            input_gain_db: 0.0,
            high_pass: HighPassCfg::default(),
            noise_suppression: NoiseSuppressionCfg::default(),
            noise_reduction: NoiseReductionCfg::default(),
            gate: GateCfg::default(),
            pop_filter: PopFilterCfg::default(),
            breath: BreathCfg::default(),
            leveler: LevelerCfg::default(),
            eq_corrective: vec![band(EqKind::Peak, 250.0, -2.5, 1.2), band(EqKind::Peak, 600.0, -1.5, 1.4), spare(1200.0), spare(2500.0)],
            auto_tone: AutoToneCfg::default(),
            dynamic_eq: DynamicEqCfg::default(),
            compressor: CompressorCfg::default(),
            opto: OptoCfg::default(),
            eq_tone: vec![
                band(EqKind::LowShelf, 140.0, 1.5, 0.7),
                band(EqKind::Peak, 3200.0, 2.5, 0.9),
                band(EqKind::HighShelf, 10000.0, 3.0, 0.7),
                band(EqKind::LowPass, 18500.0, 0.0, 0.707),
                spare(5000.0),
                spare(8000.0),
            ],
            multiband: MultibandCfg::default(),
            exciter: ExciterCfg::default(),
            saturation: SaturationCfg::default(),
            eq_master: vec![band(EqKind::LowShelf, 90.0, 0.5, 0.7), band(EqKind::HighShelf, 12000.0, 1.0, 0.7), spare(1000.0), spare(4000.0)],
            master_multiband: MasterMultibandCfg::default(),
            noise_guard: NoiseGuardCfg::default(),
            smart_mix: SmartMixCfg::default(),
            resonance: ResonanceCfg::default(),
            de_esser: DeEsserCfg::default(),
            auto_master: AutoMasterCfg::default(),
            output_gain_db: 0.0,
            clipper: ClipperCfg::default(),
            limiter: LimiterCfg::default(),
            fx: FxCfg::default(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("parsing {}", path.display())).map(Some)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_str(text)?;
        let mut cfg: Config = serde_json::from_value(value.clone())?;
        cfg.fx.normalize();
        for bands in [&mut cfg.eq_corrective, &mut cfg.eq_tone, &mut cfg.eq_master] {
            bands.truncate(MAX_BANDS);
        }
        cfg.dynamic_eq.bands.truncate(MAX_BANDS);
        if value.get("channels").is_none() {
            if let Some(n) = value.get("input_channel").and_then(|v| v.as_i64()).filter(|n| (0..=u8::MAX as i64).contains(n)) {
                cfg.channels = ChannelMode::Single(n as u8);
            }
        }
        limit_to_ranges(&mut cfg);
        Ok(cfg)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }
}
