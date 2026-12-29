use super::*;
use ogg::PacketReader;
use std::f32::consts::TAU;
use unsafe_libopus::{opus_decode_float, opus_decoder_create, opus_decoder_destroy};

fn decode(path: &Path) -> (Vec<f32>, u64) {
    let mut reader = PacketReader::new(File::open(path).unwrap());
    let head = reader.read_packet_expected().unwrap();
    assert_eq!(&head.data[..8], b"OpusHead");
    let skip = u16::from_le_bytes([head.data[10], head.data[11]]) as usize;
    let tags = reader.read_packet_expected().unwrap();
    assert_eq!(&tags.data[..8], b"OpusTags");
    let mut status = 0;
    let decoder = unsafe { opus_decoder_create(OPUS_RATE as i32, CHANNELS as i32, &mut status) };
    assert_eq!(status, OPUS_OK);
    let mut out = Vec::new();
    let mut pcm = [0f32; PACKET_FRAMES * CHANNELS];
    let mut end = 0;
    let mut closed = false;
    while let Some(p) = reader.read_packet().unwrap() {
        let n = unsafe { opus_decode_float(decoder, p.data.as_ptr(), p.data.len() as i32, pcm.as_mut_ptr(), PACKET_FRAMES as i32, 0) };
        assert_eq!(n as usize, PACKET_FRAMES);
        out.extend_from_slice(&pcm);
        end = p.absgp_page();
        closed = p.last_in_stream();
    }
    unsafe { opus_decoder_destroy(decoder) };
    assert!(closed);
    out.truncate(end as usize * CHANNELS);
    out.drain(..skip * CHANNELS);
    (out, end - skip as u64)
}

fn temp(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("micmaster-{}-{name}.opus", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn tone(i: usize, rate: f32, hz: f32) -> f32 {
    0.4 * (TAU * hz * (i as f32 / rate).fract()).sin()
}

#[test]
fn recordings_keep_length_and_sound_at_every_rate() {
    for rate in [44_100.0f32, 48_000.0, 192_000.0] {
        let path = temp(&format!("rate-{rate}"));
        let mut file = OpusFile::create(&path, rate, MAX_KBPS).unwrap();
        for i in 0..(rate * 2.5) as usize {
            file.write([tone(i, rate, 1000.0), tone(i, rate, 300.0)]).unwrap();
        }
        file.finish().unwrap();
        let size = std::fs::metadata(&path).unwrap().len() as f32;
        let (out, frames) = decode(&path);
        std::fs::remove_file(&path).unwrap();
        assert!((frames as i64 - 120_000).abs() <= 2, "{rate}: {frames} frames");
        assert!(size * 8.0 / 2.5 / 1000.0 > 300.0, "{rate}: {size} bytes");
        for (channel, hz) in [(0, 1000.0), (1, 300.0)] {
            let x: Vec<f32> = out.iter().skip(channel).step_by(CHANNELS).copied().skip(9600).take(96_000).collect();
            let turn = |i: usize| TAU * hz * i as f32 / OPUS_RATE as f32;
            let (s, c) = x.iter().enumerate().fold((0f64, 0f64), |(s, c), (i, v)| (s + (*v * turn(i).sin()) as f64, c + (*v * turn(i).cos()) as f64));
            let (s, c) = (s as f32 * 2.0 / x.len() as f32, c as f32 * 2.0 / x.len() as f32);
            let error = x.iter().enumerate().map(|(i, v)| (v - s * turn(i).sin() - c * turn(i).cos()).powi(2)).sum::<f32>() / x.len() as f32;
            let ratio = 10.0 * (0.08 / error).log10();
            assert!((s.hypot(c) - 0.4).abs() < 0.01, "{rate}: level {}", s.hypot(c));
            assert!(ratio > 40.0, "{rate}: {ratio} dB");
        }
    }
}

#[test]
fn a_recording_keeps_every_block_until_it_is_finished() {
    let path = temp("live");
    let tap: Tap = Arc::new(Mutex::new(None));
    let recording = Recording::start(&tap, path.clone(), 48_000.0, 2, 128.0).unwrap();
    for _ in 0..100 {
        tap.lock().unwrap().as_mut().unwrap().push(&[0.1; 960]);
    }
    assert_eq!(recording.lost_blocks(), 0);
    assert!(!recording.failed());
    assert_eq!(recording.finish().unwrap(), path);
    assert!(tap.lock().unwrap().is_none());
    let (_, frames) = decode(&path);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(frames, 48_000);
}

#[test]
fn an_empty_or_very_loud_recording_is_still_a_valid_file() {
    let path = temp("odd");
    OpusFile::create(&path, 48_000.0, 64.0).unwrap().finish().unwrap();
    assert_eq!(decode(&path).1, 0);
    std::fs::remove_file(&path).unwrap();
    let mut file = OpusFile::create(&path, 48_000.0, MAX_KBPS).unwrap();
    for i in 0..48_000usize {
        let v = if (i.wrapping_mul(2_654_435_761) >> 13) & 1 == 0 { 1.0 } else { -1.0 };
        file.write([v, -v]).unwrap();
    }
    file.finish().unwrap();
    assert_eq!(decode(&path).1, 48_000);
    std::fs::remove_file(&path).unwrap();
}
