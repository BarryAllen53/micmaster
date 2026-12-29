#![no_main]

use libfuzzer_sys::fuzz_target;
use micmaster::config::Config;
use micmaster::dsp::chain::{new_update_slot, Processor, FRAME};
use micmaster::meters::Meters;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 12;

fuzz_target!(|text: &str| {
    let Ok(cfg) = Config::parse(text) else { return };
    let mut processor = Processor::new(&cfg, new_update_slot(RATE, 1), Arc::new(Meters::default()), Arc::new(AtomicBool::new(false)));
    let mut noise = 1u32;
    for frame in 0..FRAMES {
        let mut input = [0f32; FRAME];
        for (i, v) in input.iter_mut().enumerate() {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = (noise >> 16) as f32 / 65_536.0 - 0.5;
            *v = 0.5 * ((frame * FRAME + i) as f32 * 0.02).sin() + 0.2 * hiss;
        }
        let mut output = [0f32; FRAME * 2];
        processor.process(&mut input, &mut output);
        assert!(output.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }
});
