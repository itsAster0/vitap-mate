#![no_main]

use std::hint::black_box;

use libfuzzer_sys::fuzz_target;
use vtop_proof::content::{Content, binding};
use vtop_proof::pattern;

fuzz_target!(|data: &[u8]| {
    let Ok(stmt) = Content::new(binding(
        "00112233445566778899aabbccddeeff",
        "0123456789abcdef0123456789abcdef",
    ))
    .statement() else {
        return;
    };
    let _ = black_box(pattern::match_plain(data, &stmt.request));
    let _ = black_box(pattern::match_plain(data, &stmt.page));
});
