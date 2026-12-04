#![no_main]

use std::hint::black_box;

use libfuzzer_sys::fuzz_target;
use vtop_proof::protocol::RevealMessage;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if let Ok(msg) = black_box(RevealMessage::from_json(&text)) {
        let _ = black_box(msg.scalar());
    }
});
