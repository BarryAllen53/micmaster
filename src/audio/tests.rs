use super::*;
use std::f32::consts::TAU;

const RATE: f32 = 48_000.0;
const BLOCK: usize = 480;

struct Rig {
    producer: HeapProd<f32>,
    side: OutputSide,
    sent: usize,
    heard: Vec<f32>,
}

impl Rig {
    fn new() -> Self {
        let target = 1440.0;
        let (producer, consumer) = HeapRb::<f32>::new(24_000).split();
        let side = OutputSide {
            resampler: Resampler::new(RATE, RATE, 1),
            base_step: 1.0,
            consumer,
            channels: 1,
            target,
            max_target: target * MAX_GROWTH,
            fill_avg: 0.0,
            primed: false,
            skipping: false,
            gain: 0.0,
            fade: 1.0 / (FADE_SECONDS * RATE),
            last: vec![0.0],
            frame: vec![0.0],
            mapping: Mapping::new(1, 1),
            mapped: vec![0.0],
            rate: RATE,
            meters: Arc::new(Meters::default()),
        };
        Self { producer, side, sent: 0, heard: Vec::new() }
    }

    fn send(&mut self) {
        let block: Vec<f32> = (self.sent..self.sent + BLOCK).map(|i| 0.5 * (TAU * 200.0 * (i as f32 / RATE).fract()).sin()).collect();
        self.producer.push_slice(&block);
        self.sent += BLOCK;
    }

    fn play(&mut self) {
        let Self { side, heard, .. } = self;
        side.next_block(BLOCK, |f| heard.push(f[0]));
    }

    fn largest_step(&self) -> f32 {
        self.heard.windows(2).fold(0f32, |a, w| a.max((w[1] - w[0]).abs()))
    }

    fn glitches(&self) -> u64 {
        self.side.meters.xruns.load(Ordering::Relaxed)
    }
}

#[test]
fn a_steady_stream_plays_without_glitches() {
    let mut rig = Rig::new();
    for _ in 0..500 {
        rig.send();
        rig.play();
    }
    assert_eq!(rig.glitches(), 0);
    assert!(rig.largest_step() < 0.015, "{}", rig.largest_step());
}

#[test]
fn a_late_microphone_is_counted_and_the_buffer_grows_without_clicks() {
    let mut rig = Rig::new();
    for i in 0..500 {
        if !(100..105).contains(&i) {
            rig.send();
        }
        rig.play();
    }
    assert_eq!(rig.glitches(), 1);
    assert!(rig.side.target > 1900.0);
    assert!(rig.largest_step() < 0.06, "{}", rig.largest_step());
}

#[test]
fn a_backlog_is_dropped_behind_a_short_fade() {
    let mut rig = Rig::new();
    for _ in 0..20 {
        rig.send();
        rig.play();
    }
    for _ in 0..20 {
        rig.send();
    }
    for _ in 0..200 {
        rig.send();
        rig.play();
    }
    assert_eq!(rig.glitches(), 1);
    assert!((rig.side.consumer.occupied_len() as f32) < rig.side.target * 2.0);
    assert!(rig.largest_step() < 0.03, "{}", rig.largest_step());
}
