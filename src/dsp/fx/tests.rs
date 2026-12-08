use super::*;
use crate::config::{AutotuneCfg, FxCfg, ReverbCfg, SpatialCfg, VocoderCfg};

const FS: f32 = 48000.0;

fn voiced(freq: f32, seconds: f32) -> Vec<f32> {
    let n = (seconds * FS) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / FS;
            (1..=18).map(|h| (std::f32::consts::TAU * freq * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.25
        })
        .collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

fn pitch_of(x: &[f32]) -> f32 {
    let lo = (FS / 900.0) as usize;
    let hi = (FS / 70.0) as usize;
    let n = x.len() - hi;
    let scores: Vec<f32> = (lo..hi)
        .map(|lag| {
            let mut dot = 0.0;
            let mut e = 1e-9;
            for i in 0..n {
                dot += x[i] * x[i + lag];
                e += x[i + lag] * x[i + lag];
            }
            dot / e.sqrt()
        })
        .collect();
    let top = scores.iter().cloned().fold(f32::MIN, f32::max);
    let peak = (1..scores.len() - 1).find(|&i| scores[i] >= scores[i - 1] && scores[i] > scores[i + 1] && scores[i] > 0.93 * top).unwrap_or(1);
    let (a, b, c) = (scores[peak - 1], scores[peak], scores[peak + 1]);
    let offset = 0.5 * (a - c) / (a - 2.0 * b + c);
    FS / ((lo + peak) as f32 + offset)
}

fn run_shifter(mut s: Shifter, input: &[f32]) -> Vec<f32> {
    input.iter().map(|x| s.process(*x)).collect()
}

#[test]
fn autotune_snaps_to_nearest_note() {
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &voiced(212.0, 1.5));
    let tail = &out[out.len() - 14400..];
    let f = pitch_of(tail);
    println!("autotune 212 Hz -> {f:.2} Hz, rms in {:.3} out {:.3}", rms(&voiced(212.0, 0.3)), rms(tail));
    assert!((f - 207.65).abs() < 2.0, "got {f}");
    assert!(rms(tail) > 0.5 * rms(&voiced(212.0, 0.3)));
}

#[test]
fn autotune_respects_scale() {
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, key: 0, scale: 1, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &voiced(212.0, 1.5));
    let f = pitch_of(&out[out.len() - 14400..]);
    println!("C major: 212 Hz -> {f:.2} Hz");
    assert!((f - 220.0).abs() < 2.5 || (f - 196.0).abs() < 2.5, "got {f}");
    assert!(f > 205.0);
}

#[test]
fn autotune_keeps_vibrato_when_humanized() {
    let n = (2.0 * FS) as usize;
    let input: Vec<f32> = {
        let mut phase = 0.0f32;
        (0..n)
            .map(|i| {
                let t = i as f32 / FS;
                let f = 207.65 * 2f32.powf(0.5 * (std::f32::consts::TAU * 5.0 * t).sin() / 12.0);
                phase += std::f32::consts::TAU * f / FS;
                (1..=18).map(|h| (phase * h as f32).sin() / h as f32).sum::<f32>() * 0.25
            })
            .collect()
    };
    let flat = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, ..AutotuneCfg::default() };
    let natural = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 1.0, ..AutotuneCfg::default() };
    let spread = |cfg: &AutotuneCfg| {
        let out = run_shifter(Shifter::autotune(FS, cfg), &input);
        let tail = &out[out.len() - 48000..];
        let freqs: Vec<f32> = tail.chunks_exact(4800).map(pitch_of).collect();
        freqs.iter().cloned().fold(0.0, f32::max) - freqs.iter().cloned().fold(f32::MAX, f32::min)
    };
    let a = spread(&flat);
    let b = spread(&natural);
    println!("pitch spread flat {a:.2} Hz, humanized {b:.2} Hz");
    assert!(b > a);
}

#[test]
fn pitch_shifter_octave_up() {
    let out = run_shifter(Shifter::pitch(FS, 12.0), &voiced(150.0, 1.5));
    let f = pitch_of(&out[out.len() - 14400..]);
    println!("+12 st: 150 -> {f:.2}");
    assert!((f - 300.0).abs() < 4.0, "got {f}");
}

#[test]
fn pitch_shifter_down_five() {
    let out = run_shifter(Shifter::pitch(FS, -5.0), &voiced(200.0, 1.5));
    let f = pitch_of(&out[out.len() - 14400..]);
    println!("-5 st: 200 -> {f:.2} (want 149.8)");
    assert!((f - 149.8).abs() < 3.0, "got {f}");
}

#[test]
fn reverb_tail_decays_near_requested_time() {
    let cfg = ReverbCfg { decay_s: 2.0, size: 1.0, damping_hz: 20000.0, predelay_ms: 0.0, ..ReverbCfg::default() };
    let mut rv = reverb::Reverb::new(FS, &cfg);
    let mut energy = Vec::new();
    let mut block = 0.0;
    for i in 0..(FS as usize * 3) {
        let x = if i == 0 { 1.0 } else { 0.0 };
        let (l, r) = rv.process(x, x);
        block += l * l + r * r;
        if (i + 1) % 4800 == 0 {
            energy.push(10.0 * (block / 4800.0 + 1e-20).log10());
            block = 0.0;
        }
    }
    println!("tail energy dB per 0.1 s: {:?}", energy.iter().map(|v| v.round()).collect::<Vec<_>>());
    let drop = energy[5] - energy[25];
    println!("drop over 2 seconds: {drop:.1} dB (60 dB expected for rt60)");
    assert!(drop > 40.0 && drop < 80.0);
}

#[test]
fn reverb_level_is_sane_for_voice() {
    let cfg = ReverbCfg { mix: 1.0, ..ReverbCfg::default() };
    let mut rv = reverb::Reverb::new(FS, &cfg);
    let input = voiced(180.0, 3.0);
    let mut out = Vec::new();
    for x in &input {
        let (l, _) = rv.process(*x, *x);
        out.push(l);
    }
    println!("reverb wet rms {:.3} vs dry {:.3}", rms(&out[out.len() / 2..]), rms(&input));
    let ratio = rms(&out[out.len() / 2..]) / rms(&input);
    assert!(ratio > 0.2 && ratio < 2.0);
}

#[test]
fn vocoder_level_is_close_to_input() {
    let cfg = VocoderCfg { enabled: true, ..VocoderCfg::default() };
    let mut v = vocoder::Vocoder::new(FS, &cfg);
    let input = voiced(150.0, 2.0);
    let out: Vec<f32> = input.iter().map(|x| v.process(*x)).collect();
    let r = rms(&out[out.len() / 2..]) / rms(&input[input.len() / 2..]);
    println!("vocoder output/input rms {r:.2}");
    assert!(r > 0.3 && r < 3.0);
}

#[test]
fn spatial_moves_between_ears() {
    let cfg = SpatialCfg { enabled: true, period_s: 4.0, ..SpatialCfg::default() };
    let mut sp = spatial::Spatial::new(FS, &cfg);
    let input = voiced(150.0, 4.0);
    let mut lr = Vec::new();
    for chunk in input.chunks(9600) {
        let (mut l, mut r) = (0.0, 0.0);
        for x in chunk {
            let (a, b) = sp.process(*x);
            l += a * a;
            r += b * b;
        }
        lr.push(10.0 * (l / r).log10());
    }
    println!("left minus right dB per 0.2 s: {:?}", lr.iter().map(|v| v.round()).collect::<Vec<_>>());
    let max = lr.iter().cloned().fold(f32::MIN, f32::max);
    let min = lr.iter().cloned().fold(f32::MAX, f32::min);
    assert!(max > 3.0 && min < -3.0);
}

#[test]
fn full_rack_stays_finite_and_bounded() {
    let mut cfg = FxCfg::default();
    cfg.autotune.enabled = true;
    cfg.pitch.enabled = true;
    cfg.bass.enabled = true;
    cfg.robot.enabled = true;
    cfg.vocoder.enabled = true;
    cfg.telephone.enabled = true;
    cfg.spatial.enabled = true;
    cfg.chorus.enabled = true;
    cfg.echo.enabled = true;
    for r in cfg.reverbs.iter_mut() {
        r.enabled = true;
    }
    for channels in [1usize, 2, 6] {
        let mut rack = Rack::new(&cfg, FS, channels);
        let input = voiced(160.0, 2.0);
        let mut peak = 0.0f32;
        for block in input.chunks_exact(480) {
            let multi: Vec<f32> = block.iter().flat_map(|x| std::iter::repeat_n(*x * 3.0, channels)).collect();
            let mut out = vec![0.0; 480 * channels.max(2)];
            rack.process(&multi, &mut out);
            assert!(out.iter().all(|v| v.is_finite()));
            peak = out.iter().fold(peak, |a, v| a.max(v.abs()));
        }
        println!("{channels} channels: peak {peak:.3}");
        assert!(peak <= 1.0);
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore)]
fn full_rack_runs_faster_than_real_time() {
    let mut cfg = FxCfg::default();
    cfg.autotune.enabled = true;
    cfg.pitch.enabled = true;
    cfg.bass.enabled = true;
    cfg.robot.enabled = true;
    cfg.vocoder.enabled = true;
    cfg.telephone.enabled = true;
    cfg.spatial.enabled = true;
    cfg.chorus.enabled = true;
    cfg.echo.enabled = true;
    for r in cfg.reverbs.iter_mut() {
        r.enabled = true;
    }
    let mut rack = Rack::new(&cfg, FS, 1);
    let input = voiced(160.0, 4.0);
    let mut out = vec![0.0; 960];
    let start = std::time::Instant::now();
    for block in input.chunks_exact(480) {
        rack.process(block, &mut out);
    }
    let factor = 4.0 / start.elapsed().as_secs_f32();
    println!("every effect at once: {factor:.0} times real time");
    assert!(factor > 3.0);
}
