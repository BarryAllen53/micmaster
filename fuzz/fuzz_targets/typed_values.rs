#![no_main]

use libfuzzer_sys::fuzz_target;
use micmaster::config::Config;
use micmaster::params::{limit_to_ranges, sections};

fuzz_target!(|input: (u16, &str)| {
    let (pick, text) = input;
    let mut cfg = Config::default();
    let all = sections(&cfg);
    let count = all.iter().map(|s| s.params.len()).sum::<usize>();
    let Some(param) = all.iter().flat_map(|s| &s.params).nth(pick as usize % count) else { return };
    if param.apply(&mut cfg, text).is_ok() {
        let before = param.value_text(&cfg);
        limit_to_ranges(&mut cfg);
        assert_eq!(before, param.value_text(&cfg));
    }
});
