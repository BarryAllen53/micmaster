#![no_main]

use libfuzzer_sys::fuzz_target;
use micmaster::updater::{extract, newer, verify, Release, CURRENT};

fuzz_target!(|data: &[u8]| {
    if let Ok(program) = extract(data) {
        assert!(program.starts_with(b"MZ"));
    }
    let (sums, payload) = data.split_at(data.len().min(80));
    let _ = verify(payload, sums);
    if let Ok(release) = serde_json::from_slice::<Release>(data) {
        assert!(!(newer(&release.tag_name, CURRENT) && newer(CURRENT, &release.tag_name)));
    }
});
