#![allow(clippy::chunks_exact_to_as_chunks)]

use super::scale::Grid;
use super::*;
use crate::config::{AutotuneCfg, FxCfg, NoteTuneCfg, ReverbCfg, SpatialCfg, VocoderCfg};

const FS: f32 = 48000.0;

fn everything() -> FxCfg {
    let mut cfg = FxCfg::default();
    cfg.autotune.enabled = true;
    cfg.note_tune.enabled = true;
    cfg.pitch.enabled = true;
    cfg.bass.enabled = true;
    cfg.robot.enabled = true;
    cfg.vocoder.enabled = true;
    cfg.telephone.enabled = true;
    cfg.spatial.enabled = true;
    cfg.chorus.enabled = true;
    cfg.echo.enabled = true;
    cfg.flanger.enabled = true;
    cfg.phaser.enabled = true;
    cfg.tremolo.enabled = true;
    cfg.vibrato.enabled = true;
    cfg.overdrive.enabled = true;
    cfg.bitcrusher.enabled = true;
    cfg.tape.enabled = true;
    cfg.harmonizer.enabled = true;
    cfg.octaver.enabled = true;
    cfg.underwater.enabled = true;
    cfg.trance_gate.enabled = true;
    cfg.auto_wah.enabled = true;
    cfg.auto_pan.enabled = true;
    cfg.doubler.enabled = true;
    for r in cfg.reverbs.iter_mut() {
        r.enabled = true;
    }
    cfg
}

fn only(mut set: impl FnMut(&mut FxCfg)) -> FxCfg {
    let mut cfg = FxCfg::default();
    set(&mut cfg);
    cfg
}

fn render(cfg: &FxCfg, input: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut rack = Rack::new(cfg, FS, 1);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut out = vec![0.0; 960];
    for block in input.chunks_exact(480) {
        rack.process(block, &mut out);
        for f in out.chunks_exact(2) {
            left.push(f[0]);
            right.push(f[1]);
        }
    }
    (left, right)
}

fn block_levels(x: &[f32], block: usize) -> Vec<f32> {
    x.chunks_exact(block).map(rms).collect()
}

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
fn natural_vibrato_keeps_or_removes_vibrato() {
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
    let flat = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, natural_vibrato: 0.0, ..AutotuneCfg::default() };
    let natural = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, natural_vibrato: 1.0, ..AutotuneCfg::default() };
    let spread = |cfg: &AutotuneCfg| {
        let out = run_shifter(Shifter::autotune(FS, cfg), &input);
        let tail = &out[out.len() - 48000..];
        let freqs: Vec<f32> = tail.chunks_exact(1600).map(pitch_of).collect();
        freqs.iter().cloned().fold(0.0, f32::max) - freqs.iter().cloned().fold(f32::MAX, f32::min)
    };
    let a = spread(&flat);
    let b = spread(&natural);
    println!("pitch spread with vibrato removed {a:.2} Hz, kept {b:.2} Hz");
    assert!(b > 2.0 * a);
    assert!(b > 8.0);
}

#[test]
fn pitch_shifter_octave_up() {
    let out = run_shifter(Shifter::voice(FS, 12.0, 0.0), &voiced(150.0, 1.5));
    let f = pitch_of(&out[out.len() - 14400..]);
    println!("+12 st: 150 -> {f:.2}");
    assert!((f - 300.0).abs() < 4.0, "got {f}");
}

#[test]
fn pitch_shifter_down_five() {
    let out = run_shifter(Shifter::voice(FS, -5.0, 0.0), &voiced(200.0, 1.5));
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
    let cfg = everything();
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
    assert!(crate::power::keep_full_speed());
    let cfg = everything();
    let mut rack = Rack::new(&cfg, FS, 1);
    let input = voiced(160.0, 4.0);
    let mut out = vec![0.0; 960];
    let start = std::time::Instant::now();
    for block in input.chunks_exact(480) {
        rack.process(block, &mut out);
    }
    let factor = 4.0 / start.elapsed().as_secs_f32();
    println!("every effect at once: {factor:.0} times real time");
    assert!(factor > 2.0);
}

fn glide_voice(notes: &[(f32, f32)], cents_off: f32, noise: f32) -> (Vec<f32>, Vec<(usize, usize, f32)>) {
    let mut out = Vec::new();
    let mut spans = Vec::new();
    let mut phase = 0.0f32;
    let mut current = notes[0].0;
    let mut seed = 12345u32;
    for (hz, seconds) in notes {
        let target = *hz * 2f32.powf(cents_off / 1200.0);
        let n = (seconds * FS) as usize;
        let start = out.len();
        for i in 0..n {
            current += (target - current) * (1.0 - (-1.0 / (0.02 * FS)).exp());
            phase += std::f32::consts::TAU * current / FS;
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let hiss = (seed as f32 / u32::MAX as f32 - 0.5) * noise;
            let v: f32 = (1..=16).map(|h| (phase * h as f32).sin() / h as f32).sum::<f32>() * 0.25;
            out.push(v + hiss);
            let _ = i;
        }
        spans.push((start, out.len(), *hz));
    }
    (out, spans)
}

fn cents(a: f32, b: f32) -> f32 {
    1200.0 * (a / b).log2()
}

#[test]
fn autotune_lands_every_note_of_a_melody_within_ten_cents() {
    let melody = [(220.0, 0.8), (246.94, 0.8), (277.18, 0.8), (329.63, 0.8), (293.66, 0.8), (246.94, 0.8)];
    let (input, spans) = glide_voice(&melody, 35.0, 0.0);
    let cfg = AutotuneCfg { enabled: true, key: 9, scale: 1, retune_ms: 20.0, humanize: 0.0, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &input);
    for (start, end, hz) in spans {
        let seg = &out[end - 7200..end - 2400];
        let f = pitch_of(seg);
        println!("note {hz:.1}: output {f:.2} Hz, error {:.1} cents", cents(f, hz));
        assert!(cents(f, hz).abs() < 10.0, "note {hz} got {f}");
        assert!(end > start);
    }
}

#[test]
fn autotune_does_not_jump_octaves_on_a_noisy_voice() {
    let melody = [(196.0, 1.5), (261.63, 1.5)];
    let (input, spans) = glide_voice(&melody, -25.0, 0.12);
    let cfg = AutotuneCfg { enabled: true, retune_ms: 30.0, humanize: 0.0, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &input);
    let mut worst = 0.0f32;
    for (_, end, hz) in spans {
        for k in 0..6 {
            let seg = &out[end - 28800 + k * 4800..end - 28800 + (k + 1) * 4800];
            worst = worst.max(cents(pitch_of(seg), hz).abs());
        }
    }
    println!("worst deviation on a noisy voice: {worst:.1} cents");
    assert!(worst < 25.0);
}

#[test]
fn autotune_output_is_clean_and_periodic() {
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &voiced(212.0, 1.5));
    let tail = &out[out.len() - 9600..];
    let period = (FS / 207.65) as usize;
    let n = tail.len() - period * 2;
    let (mut dot, mut a, mut b) = (0.0, 1e-9, 1e-9);
    for i in 0..n {
        dot += tail[i] * tail[i + period];
        a += tail[i] * tail[i];
        b += tail[i + period] * tail[i + period];
    }
    let similarity = dot / (a * b).sqrt();
    println!("period-to-period similarity {similarity:.3}");
    assert!(similarity > 0.95);
}

#[test]
fn voice_type_cuts_the_delay() {
    let delay = |voice: u8| Shifter::autotune(FS, &AutotuneCfg { voice, ..AutotuneCfg::default() }).latency() as f32 / FS * 1000.0;
    let (wide, low, medium, high) = (delay(0), delay(1), delay(2), delay(3));
    println!("delay in ms: wide {wide:.1}, low {low:.1}, medium {medium:.1}, high {high:.1}");
    assert!(high < 20.0 && medium < 30.0 && high < medium && medium < wide);
}

#[test]
fn high_voice_setting_tracks_a_soprano() {
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, voice: 3, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &voiced(880.0 * 2f32.powf(0.3 / 12.0), 1.5));
    let f = pitch_of(&out[out.len() - 9600..]);
    println!("soprano 883 Hz -> {f:.2} Hz");
    assert!(cents(f, 880.0).abs() < 8.0, "got {f}");
}

#[test]
fn flex_tune_leaves_far_notes_alone() {
    let input = voiced(220.0 * 2f32.powf(0.4 / 12.0), 1.5);
    let every = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, flex_tune_cents: 0.0, ..AutotuneCfg::default() };
    let flex = AutotuneCfg { flex_tune_cents: 30.0, ..every.clone() };
    let every_f = pitch_of(&run_shifter(Shifter::autotune(FS, &every), &input)[input.len() - 9600..]);
    let flex_f = pitch_of(&run_shifter(Shifter::autotune(FS, &flex), &input)[input.len() - 9600..]);
    println!("40 cents off: every note {every_f:.2} Hz, flex-tune 30 cents {flex_f:.2} Hz");
    assert!(cents(every_f, 220.0).abs() < 3.0);
    assert!(cents(flex_f, 220.0) > 30.0);
}

#[test]
fn added_vibrato_moves_the_pitch() {
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, vibrato_cents: 50.0, vibrato_rate_hz: 5.0, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &voiced(220.0, 3.0));
    let seg = &out[out.len() - 48000..];
    let freqs: Vec<f32> = seg.chunks_exact(2400).map(pitch_of).collect();
    let spread = cents(freqs.iter().cloned().fold(0.0, f32::max), freqs.iter().cloned().fold(f32::MAX, f32::min));
    println!("vibrato spread {spread:.1} cents");
    assert!(spread > 30.0);
}

#[test]
fn formant_shift_keeps_the_pitch() {
    let base = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, ..AutotuneCfg::default() };
    let shifted = AutotuneCfg { formant: 4.0, ..base.clone() };
    let input = voiced(220.0, 1.5);
    let a = pitch_of(&run_shifter(Shifter::autotune(FS, &base), &input)[input.len() - 9600..]);
    let b_out = run_shifter(Shifter::autotune(FS, &shifted), &input);
    let b = pitch_of(&b_out[input.len() - 9600..]);
    println!("formant +4: pitch {a:.2} -> {b:.2}, rms {:.3}", rms(&b_out[input.len() - 9600..]));
    assert!(cents(a, b).abs() < 8.0);
    assert!(rms(&b_out[input.len() - 9600..]) > 0.05);
}

#[test]
fn custom_scale_and_concert_pitch_are_used() {
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, scale: 10, custom_notes: 1 << 4, reference_hz: 432.0, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &voiced(300.0, 1.5));
    let f = pitch_of(&out[out.len() - 9600..]);
    let e_near = 432.0 * 2f32.powf((64.0 - 69.0) / 12.0);
    println!("only E allowed at A=432: 300 Hz -> {f:.2} Hz (E4 is {e_near:.2})");
    assert!(cents(f, e_near).abs() < 8.0);
}

fn path_voice(points: &[(f32, f32)]) -> Vec<f32> {
    let mut out = Vec::new();
    let mut phase = 0.0f32;
    for pair in points.windows(2) {
        let ((f0, _), (f1, seconds)) = (pair[0], pair[1]);
        let n = (seconds * FS) as usize;
        for i in 0..n {
            let f = f0 * (f1 / f0).powf(i as f32 / n as f32);
            phase += std::f32::consts::TAU * f / FS;
            out.push((1..=16).map(|h| (phase * h as f32).sin() / h as f32).sum::<f32>() * 0.25);
        }
    }
    out
}

fn slide_error(keep: f32) -> f32 {
    let input = path_voice(&[(220.0, 0.0), (220.0, 0.7), (277.18, 0.3), (277.18, 0.7)]);
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, glide_keep: keep, ..AutotuneCfg::default() };
    let mut sh = Shifter::autotune(FS, &cfg);
    let lag = sh.latency();
    let out: Vec<f32> = input.iter().map(|x| sh.process(*x)).collect();
    let (mut total, mut count) = (0.0, 0);
    let start = (0.78 * FS) as usize;
    let end = (0.92 * FS) as usize;
    let mut at = start;
    while at + 1920 <= end {
        let heard = pitch_of(&out[at + lag..at + lag + 1920]);
        let sung = pitch_of(&input[at..at + 1920]);
        total += cents(heard, sung).abs();
        count += 1;
        at += 960;
    }
    total / count as f32
}

#[test]
fn slides_are_kept_when_slide_protection_is_on() {
    let kept = slide_error(1.0);
    let flattened = slide_error(0.0);
    println!("average distance from your slide: protected {kept:.1} cents, unprotected {flattened:.1} cents");
    assert!(kept < 15.0);
    assert!(flattened > kept * 1.5);
}

#[test]
fn slide_then_landing_ends_on_the_note() {
    let input = path_voice(&[(220.0, 0.0), (220.0, 0.6), (279.0, 0.25), (279.0, 0.9)]);
    let cfg = AutotuneCfg { enabled: true, retune_ms: 30.0, humanize: 0.0, glide_keep: 1.0, ..AutotuneCfg::default() };
    let out = run_shifter(Shifter::autotune(FS, &cfg), &input);
    let f = pitch_of(&out[out.len() - 9600..]);
    println!("slide to 279 Hz lands on {f:.2} Hz (C sharp 4 is 277.18)");
    assert!(cents(f, 277.18).abs() < 5.0);
}

#[test]
fn rast_keeps_the_segah_note_that_chromatic_would_flatten() {
    let segah = 261.63 * 2f32.powf(17.0 * 1200.0 / 53.0 / 1200.0);
    let sung = segah * 2f32.powf(9.0 / 1200.0);
    let rast = AutotuneCfg { enabled: true, retune_ms: 0.0, humanize: 0.0, key: 0, scale: 11, ..AutotuneCfg::default() };
    let chromatic = AutotuneCfg { scale: 0, ..rast.clone() };
    let input = voiced(sung, 1.5);
    let in_rast = pitch_of(&run_shifter(Shifter::autotune(FS, &rast), &input)[input.len() - 9600..]);
    let in_chromatic = pitch_of(&run_shifter(Shifter::autotune(FS, &chromatic), &input)[input.len() - 9600..]);
    println!("segah is {segah:.2} Hz, sung {sung:.2}: rast {in_rast:.2}, chromatic {in_chromatic:.2}");
    assert!(cents(in_rast, segah).abs() < 4.0);
    assert!(cents(in_chromatic, 329.63).abs() < 4.0);
}

fn vibrato_voice(center: f32, cents_depth: f32, seconds: f32) -> Vec<f32> {
    let n = (seconds * FS) as usize;
    let mut phase = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / FS;
            let f = center * 2f32.powf(cents_depth / 1200.0 * (std::f32::consts::TAU * 5.5 * t).sin());
            phase += std::f32::consts::TAU * f / FS;
            (1..=18).map(|h| (phase * h as f32).sin() / h as f32).sum::<f32>() * 0.25
        })
        .collect()
}

fn note_cfg() -> NoteTuneCfg {
    NoteTuneCfg { enabled: true, key: 0, scale: 0, ..NoteTuneCfg::default() }
}

#[test]
fn note_correction_moves_a_flat_note_onto_the_scale() {
    let out = run_shifter(Shifter::note_tune(FS, &note_cfg()), &voiced(212.0, 2.0));
    let f = pitch_of(&out[out.len() - 9600..]);
    println!("note correction 212 Hz -> {f:.2} Hz (G sharp 3 is 207.65)");
    assert!(cents(f, 207.65).abs() < 4.0, "got {f}");
}

#[test]
fn note_correction_keeps_the_singers_vibrato() {
    let input = vibrato_voice(212.0, 40.0, 3.0);
    let out = run_shifter(Shifter::note_tune(FS, &note_cfg()), &input);
    let tail = &out[out.len() - 48000..];
    let freqs: Vec<f32> = tail.chunks_exact(1600).map(pitch_of).collect();
    let mean = freqs.iter().map(|f| f.log2()).sum::<f32>() / freqs.len() as f32;
    let hi = freqs.iter().cloned().fold(0.0, f32::max);
    let lo = freqs.iter().cloned().fold(f32::MAX, f32::min);
    let center = 2f32.powf(mean);
    println!("vibrato kept: center {center:.2} Hz, spread {:.1} cents", cents(hi, lo));
    assert!(cents(center, 207.65).abs() < 8.0);
    assert!(cents(hi, lo) > 45.0);
}

#[test]
fn note_correction_lands_every_note_of_a_melody() {
    let melody =
        [(220.0 * 2f32.powf(0.3 / 12.0), 0.8), (246.94 * 2f32.powf(-0.35 / 12.0), 0.8), (277.18 * 2f32.powf(0.25 / 12.0), 0.8), (329.63 * 2f32.powf(-0.3 / 12.0), 0.8)];
    let (mut input, spans) = glide_voice(&melody, 0.0, 0.0);
    input.extend(std::iter::repeat_n(0.0, 24000));
    let cfg = NoteTuneCfg { key: 9, scale: 1, ..note_cfg() };
    let mut sh = Shifter::note_tune(FS, &cfg);
    let lag = sh.latency();
    let out: Vec<f32> = input.iter().map(|x| sh.process(*x)).collect();
    for ((_, end, _), want) in spans.iter().zip([220.0, 246.94, 277.18, 329.63]) {
        let at = end + lag;
        let f = pitch_of(&out[at - 7200..at - 2400]);
        println!("note correction: {want:.1} Hz note comes out at {f:.2} Hz, error {:.1} cents", cents(f, want));
        assert!(cents(f, want).abs() < 8.0, "note {want} got {f}");
    }
}

#[test]
fn note_correction_finds_the_key_by_itself() {
    let tune = [(261.63, 0.9), (329.63, 0.5), (392.0, 0.8), (261.63, 0.5), (293.66, 0.4), (349.23, 0.4), (440.0, 0.4), (493.88, 0.4), (523.25, 0.9)];
    let melody: Vec<(f32, f32)> = tune.iter().chain(tune.iter()).chain(tune.iter()).copied().collect();
    let (input, _) = glide_voice(&melody, 20.0, 0.0);
    let cfg = NoteTuneCfg { enabled: true, ..NoteTuneCfg::default() };
    let mut sh = Shifter::note_tune(FS, &cfg);
    for x in &input {
        sh.process(*x);
    }
    let (_, _, key) = sh.readout();
    println!("key found: {key}");
    assert_eq!(key, 0.0);
}

#[test]
fn unvoiced_sounds_pass_through_untouched() {
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..48000)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
        })
        .collect();
    let cfg = AutotuneCfg { enabled: true, retune_ms: 0.0, ..AutotuneCfg::default() };
    let mut sh = Shifter::autotune(FS, &cfg);
    let lag = sh.latency();
    let out: Vec<f32> = noise.iter().map(|x| sh.process(*x)).collect();
    let err: f32 = (24000..47000 - lag).map(|i| (out[i + lag] - noise[i]).abs()).fold(0.0, f32::max);
    println!("largest difference on a whisper: {err:.5}");
    assert!(err < 1e-4);
}

#[test]
fn every_makam_scale_closes_the_octave_and_stays_ordered() {
    for scale in 11..20u8 {
        let t = Grid::new(scale as usize, 0, 0.0, 0);
        let notes: Vec<f32> = (0..24).map(|i| t.nearest(60.0 + i as f32 * 0.5)).collect();
        assert!(notes.windows(2).all(|w| w[1] >= w[0]), "scale {scale}");
        let octave = t.nearest(72.2) - t.nearest(60.2);
        assert!((octave - 12.0).abs() < 0.01, "scale {scale}: {octave}");
    }
}

#[test]
fn every_new_effect_changes_the_sound_and_stays_sane() {
    let input = voiced(170.0, 3.0);
    let cases: Vec<(&str, FxCfg)> = vec![
        ("flanger", only(|c| c.flanger.enabled = true)),
        ("phaser", only(|c| c.phaser.enabled = true)),
        ("tremolo", only(|c| c.tremolo.enabled = true)),
        ("vibrato", only(|c| c.vibrato.enabled = true)),
        ("overdrive", only(|c| c.overdrive.enabled = true)),
        ("bitcrusher", only(|c| c.bitcrusher.enabled = true)),
        ("tape", only(|c| c.tape.enabled = true)),
        ("harmonizer", only(|c| c.harmonizer.enabled = true)),
        ("octaver", only(|c| c.octaver.enabled = true)),
        ("underwater", only(|c| c.underwater.enabled = true)),
        ("trance gate", only(|c| c.trance_gate.enabled = true)),
        ("auto wah", only(|c| c.auto_wah.enabled = true)),
        ("auto pan", only(|c| c.auto_pan.enabled = true)),
        ("doubler", only(|c| c.doubler.enabled = true)),
        (
            "formant",
            only(|c| {
                c.pitch.enabled = true;
                c.pitch.semitones = 0.0;
                c.pitch.formant = 4.0;
            }),
        ),
    ];
    for (name, cfg) in cases {
        let (l, r) = render(&cfg, &input);
        let tail = l.len() / 2;
        assert!(l.iter().chain(r.iter()).all(|v| v.is_finite() && v.abs() <= 1.0), "{name} is not bounded");
        let level = rms(&l[tail..]);
        assert!(level > 0.02, "{name} is nearly silent: {level}");
        assert!(level < 1.0, "{name} is far too loud: {level}");
        let difference: f32 = l[tail..].iter().zip(input[tail..].iter()).map(|(a, b)| (a - b).abs()).sum::<f32>() / (l.len() - tail) as f32;
        let aligned: f32 = l[tail + 2000..].iter().zip(input[tail..].iter()).map(|(a, b)| (a - b).abs()).sum::<f32>() / (l.len() - tail - 2000) as f32;
        assert!(difference.min(aligned) > 1e-3, "{name} does not change the sound: {difference} {aligned}");
    }
}

#[test]
fn tremolo_moves_the_volume() {
    let cfg = only(|c| c.tremolo.enabled = true);
    let (l, _) = render(&cfg, &voiced(170.0, 2.0));
    let levels = block_levels(&l[24000..], 960);
    let max = levels.iter().cloned().fold(f32::MIN, f32::max);
    let min = levels.iter().cloned().fold(f32::MAX, f32::min);
    assert!(max / min > 2.0, "volume moves only {max} to {min}");
}

#[test]
fn bitcrusher_limits_the_number_of_levels() {
    let cfg = only(|c| {
        c.bitcrusher.enabled = true;
        c.bitcrusher.bits = 3.0;
    });
    let quiet: Vec<f32> = voiced(170.0, 1.0).iter().map(|v| v * 0.4).collect();
    let (l, _) = render(&cfg, &quiet);
    let mut values: Vec<i32> = l.iter().map(|v| (v * 4096.0).round() as i32).collect();
    values.sort_unstable();
    values.dedup();
    assert!(values.len() <= 9, "{} distinct levels", values.len());
}

#[test]
fn octaver_plays_an_octave_lower() {
    let cfg = only(|c| {
        c.octaver.enabled = true;
        c.octaver.dry = 0.0;
        c.octaver.down = 1.0;
    });
    let (l, _) = render(&cfg, &voiced(240.0, 3.0));
    let part = &l[l.len() / 2..l.len() / 2 + 48000];
    let at = |hz: f32| {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, v) in part.iter().enumerate() {
            let a = std::f32::consts::TAU * hz * i as f32 / FS;
            re += v * a.cos();
            im += v * a.sin();
        }
        (re * re + im * im).sqrt()
    };
    assert!(at(120.0) > 0.25 * at(240.0), "no energy an octave down: {} against {}", at(120.0), at(240.0));
}

#[test]
fn trance_gate_cuts_the_voice_in_steps() {
    let cfg = only(|c| c.trance_gate.enabled = true);
    let (l, _) = render(&cfg, &voiced(170.0, 2.0));
    let levels = block_levels(&l[24000..], 240);
    let max = levels.iter().cloned().fold(f32::MIN, f32::max);
    let min = levels.iter().cloned().fold(f32::MAX, f32::min);
    assert!(min < max * 0.2, "gate never closes: {min} {max}");
}

#[test]
fn underwater_removes_treble() {
    let tone: Vec<f32> = (0..48000).map(|i| 0.3 * (std::f32::consts::TAU * 4000.0 * i as f32 / FS).sin()).collect();
    let cfg = only(|c| c.underwater.enabled = true);
    let (l, _) = render(&cfg, &tone);
    assert!(rms(&l[24000..]) < 0.1 * rms(&tone[24000..]), "treble level {}", rms(&l[24000..]));
}

#[test]
fn auto_pan_swings_between_ears() {
    let cfg = only(|c| c.auto_pan.enabled = true);
    let (l, r) = render(&cfg, &voiced(170.0, 4.0));
    let balance: Vec<f32> = block_levels(&l, 4800).iter().zip(block_levels(&r, 4800)).map(|(a, b)| 20.0 * (a / b.max(1e-6)).log10()).collect();
    let max = balance.iter().cloned().fold(f32::MIN, f32::max);
    let min = balance.iter().cloned().fold(f32::MAX, f32::min);
    assert!(max > 3.0 && min < -3.0, "balance range {min} to {max}");
}

#[test]
fn doubler_fills_both_sides_differently() {
    let cfg = only(|c| c.doubler.enabled = true);
    let (l, r) = render(&cfg, &voiced(170.0, 2.0));
    let tail = l.len() / 2;
    let diff: Vec<f32> = l[tail..].iter().zip(r[tail..].iter()).map(|(a, b)| a - b).collect();
    assert!(rms(&diff) > 0.05 * rms(&l[tail..]), "both sides are the same");
}

#[test]
fn ducking_makes_reverb_quieter_while_you_speak() {
    let loud = |duck: f32| {
        let cfg = only(|c| {
            c.duck = duck;
            c.reverbs[0].enabled = true;
            c.reverbs[0].mix = 1.0;
        });
        let (l, r) = render(&cfg, &voiced(170.0, 3.0));
        let (dry_l, _) = render(&only(|_| {}), &voiced(170.0, 3.0));
        let wet: Vec<f32> = l.iter().zip(r.iter()).zip(dry_l.iter()).map(|((a, b), d)| 0.5 * (a + b) - d).collect();
        rms(&wet[wet.len() / 2..])
    };
    let (open, ducked) = (loud(0.0), loud(1.0));
    assert!(ducked < 0.5 * open, "ducked {ducked} open {open}");
}

#[test]
fn reverb_blooms_back_after_you_stop() {
    let mut input = voiced(170.0, 1.0);
    input.extend(std::iter::repeat_n(0.0, 48000));
    let cfg = only(|c| {
        c.duck = 1.0;
        c.reverbs[5].enabled = true;
        c.reverbs[5].mix = 1.0;
    });
    let (l, _) = render(&cfg, &input);
    assert!(rms(&l[48000 + 24000..48000 * 2]) > 0.005, "tail never returns");
}

#[test]
fn every_reverb_preset_is_stable() {
    for i in 0..crate::config::REVERB_PRESETS.len() {
        let cfg = only(|c| {
            c.reverbs[i].enabled = true;
            c.reverbs[i].mix = 1.0;
        });
        let mut input = voiced(170.0, 1.0);
        input.extend(std::iter::repeat_n(0.0, 48000 * 6));
        let (l, _) = render(&cfg, &input);
        assert!(l.iter().all(|v| v.is_finite()));
        assert!(rms(&l[l.len() - 4800..]) < 0.02, "{} is still ringing", crate::config::REVERB_PRESETS[i].0);
    }
}

#[test]
fn old_configs_get_the_new_reverbs() {
    let mut cfg = FxCfg::default();
    cfg.reverbs.truncate(8);
    cfg.normalize();
    assert_eq!(cfg.reverbs.len(), crate::config::REVERB_PRESETS.len());
}

#[test]
fn settings_change_keeps_effect_state_running() {
    let input = voiced(170.0, 2.0);
    let cfg = everything();
    let mut a = Rack::new(&cfg, FS, 1);
    let mut out = vec![0.0; 960];
    for block in input.chunks_exact(480).take(60) {
        a.process(block, &mut out);
    }
    let mut b = Rack::new(&cfg, FS, 1);
    b.adopt(&a);
    for block in input.chunks_exact(480).skip(60).take(20) {
        b.process(block, &mut out);
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }
}

fn render_stereo(cfg: &FxCfg, left: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut rack = Rack::new(cfg, FS, 2);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let mut out = vec![0.0; 960];
    for block in left.chunks_exact(480) {
        let input: Vec<f32> = block.iter().flat_map(|&v| [v, 0.0]).collect();
        rack.process(&input, &mut out);
        for f in out.chunks_exact(2) {
            l.push(f[0]);
            r.push(f[1]);
        }
    }
    (l, r)
}

#[test]
fn inserts_keep_a_stereo_input_stereo() {
    let input = voiced(180.0, 1.0);
    let cfg = only(|c| {
        c.pitch.enabled = true;
        c.pitch.semitones = 3.0;
        c.bass.enabled = true;
        c.tremolo.enabled = true;
    });
    let (l, r) = render_stereo(&cfg, &input);
    let skip = 24000;
    assert!(rms(&l[skip..]) > 0.02, "left lost");
    assert!(rms(&r[skip..]) < 0.001, "right got leakage {}", rms(&r[skip..]));
}

#[test]
fn only_the_8d_effect_folds_stereo_to_mono() {
    let input = voiced(180.0, 1.0);
    let cfg = only(|c| c.spatial.enabled = true);
    let (l, r) = render_stereo(&cfg, &input);
    let skip = 24000;
    assert!(rms(&l[skip..]) > 0.01 && rms(&r[skip..]) > 0.01);
}

fn midi_hz(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}

fn singer(notes: &[(f32, f32)], seed: u32) -> (Vec<f32>, Vec<(usize, usize, f32)>) {
    let mut out = Vec::new();
    let mut spans = Vec::new();
    let mut phase = 0.0f32;
    let mut state = seed;
    let mut rand = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    let mut current = midi_hz(notes[0].0);
    for (m, seconds) in notes {
        let off = (rand() - 0.5) * 70.0;
        let scoop = -40.0 - rand() * 60.0;
        let depth = 15.0 + rand() * 25.0;
        let rate = 5.0 + rand();
        let n = (seconds * FS) as usize;
        let gap = if rand() < 0.4 { (0.06 * FS) as usize } else { 0 };
        let start = out.len();
        for i in 0..n {
            let t = i as f32 / FS;
            let ramp = ((t - 0.25) / 0.35).clamp(0.0, 1.0);
            let cents = off + scoop * (-t / 0.05).exp() + depth * ramp * ramp * (3.0 - 2.0 * ramp) * (std::f32::consts::TAU * rate * t).sin();
            current += (midi_hz(*m) * 2f32.powf(cents / 1200.0) - current) * (1.0 - (-1.0 / (0.025 * FS)).exp());
            phase = (phase + std::f32::consts::TAU * current / FS) % std::f32::consts::TAU;
            let v: f32 = (1..=16).map(|h| (phase * h as f32).sin() / h as f32).sum::<f32>() * 0.25;
            out.push(if i + gap >= n { 0.0 } else { v });
        }
        spans.push((start, start + n - gap, *m));
    }
    (out, spans)
}

type Step = (i8, f32);

const MAJOR_TUNE: [Step; 34] = [
    (7, 0.5),
    (4, 0.35),
    (2, 0.35),
    (0, 0.7),
    (2, 0.3),
    (4, 0.3),
    (7, 0.6),
    (7, 0.4),
    (9, 0.5),
    (7, 0.8),
    (4, 0.35),
    (2, 0.35),
    (4, 0.3),
    (2, 0.3),
    (0, 0.9),
    (-1, 0.4),
    (0, 0.4),
    (2, 0.5),
    (4, 0.6),
    (5, 0.3),
    (4, 0.3),
    (2, 0.4),
    (0, 0.7),
    (-1, 0.35),
    (-3, 0.5),
    (-1, 0.35),
    (0, 0.8),
    (4, 0.4),
    (2, 0.4),
    (7, 0.6),
    (11, 0.45),
    (4, 0.35),
    (2, 0.35),
    (0, 1.0),
];
const FIFTH_TUNE: [Step; 24] = [
    (7, 0.6),
    (7, 0.3),
    (9, 0.3),
    (11, 0.6),
    (9, 0.3),
    (7, 0.9),
    (4, 0.4),
    (7, 0.4),
    (14, 0.7),
    (12, 0.3),
    (11, 0.4),
    (9, 0.6),
    (7, 0.8),
    (2, 0.4),
    (7, 0.5),
    (5, 0.4),
    (4, 0.9),
    (11, 0.4),
    (14, 0.6),
    (11, 0.4),
    (9, 0.4),
    (7, 0.5),
    (4, 0.4),
    (7, 1.0),
];
const MINOR_TUNE: [Step; 24] = [
    (0, 0.6),
    (2, 0.3),
    (3, 0.5),
    (5, 0.3),
    (7, 0.8),
    (8, 0.4),
    (7, 0.4),
    (5, 0.4),
    (3, 0.6),
    (2, 0.4),
    (0, 0.8),
    (-1, 0.5),
    (0, 0.6),
    (3, 0.4),
    (7, 0.6),
    (12, 0.8),
    (11, 0.5),
    (12, 0.6),
    (8, 0.4),
    (7, 0.6),
    (5, 0.4),
    (3, 0.4),
    (2, 0.5),
    (0, 1.0),
];

fn song(tonic: f32, tune: &[Step], repeats: usize) -> Vec<(f32, f32)> {
    (0..repeats).flat_map(|_| tune.iter().map(move |(s, l)| (tonic + *s as f32, *l))).collect()
}

fn wrong_notes(out: &[f32], spans: &[(usize, usize, f32)], lag: usize, skip: usize) -> (usize, f32) {
    let mut wrong = 0;
    let mut worst = 0.0f32;
    for (start, end, m) in spans.iter().skip(skip) {
        if end - start < (0.28 * FS) as usize {
            continue;
        }
        let mut ms: Vec<f32> =
            out[start + lag + (0.12 * FS) as usize..end + lag - (0.04 * FS) as usize].chunks_exact(1920).map(|c| 69.0 + 12.0 * (pitch_of(c) / 440.0).log2()).collect();
        ms.sort_by(|x, y| x.total_cmp(y));
        let err = (ms[ms.len() / 2] - m) * 100.0;
        if err.abs() > 50.0 {
            wrong += 1;
        }
        worst = worst.max(err.abs());
    }
    (wrong, worst)
}

fn sing_through(mut sh: Shifter, notes: &[(f32, f32)], seed: u32, skip: usize) -> (usize, f32, f32) {
    let (mut input, spans) = singer(notes, seed);
    let lag = sh.latency();
    input.extend(std::iter::repeat_n(0.0, lag + 4800));
    let out: Vec<f32> = input.iter().map(|x| sh.process(*x)).collect();
    let (wrong, worst) = wrong_notes(&out, &spans, lag, skip);
    (wrong, worst, sh.readout().2)
}

#[test]
fn automatic_key_keeps_every_sung_note_on_the_right_note() {
    let cases: [(&str, f32, &[Step], f32); 4] = [
        ("G major", 55.0, &MAJOR_TUNE, 7.0),
        ("B major", 47.0, &MAJOR_TUNE, 11.0),
        ("G major on the fifth", 55.0, &FIFTH_TUNE, 7.0),
        ("E minor", 52.0, &MINOR_TUNE, 16.0),
    ];
    for (name, tonic, tune, want) in cases {
        let notes = song(tonic, tune, 2);
        let nt = NoteTuneCfg { enabled: true, ..NoteTuneCfg::default() };
        let (nw, nworst, nkey) = sing_through(Shifter::note_tune(FS, &nt), &notes, 1234, tune.len());
        let at = AutotuneCfg { enabled: true, key: 12, ..AutotuneCfg::default() };
        let (aw, aworst, akey) = sing_through(Shifter::autotune(FS, &at), &notes, 1234, tune.len());
        println!("{name}: note correction key {nkey}, {nw} wrong, worst {nworst:.0} cents | autotune key {akey}, {aw} wrong, worst {aworst:.0} cents");
        assert_eq!(nw + aw, 0, "{name}");
        assert_eq!(nkey, want, "{name}");
        assert_eq!(akey, want, "{name}");
    }
}
