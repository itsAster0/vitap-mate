#![no_main]

use std::hint::black_box;
use std::sync::OnceLock;
use std::time::Duration;

use libfuzzer_sys::fuzz_target;
use vtop_proof::content::{Content, binding};
use vtop_proof::{CertificateDer, TrustAnchor, UnixTime, tls12};

const FAKE_CA_DER: &[u8] = include_bytes!("../../assets/fake/ca.der");

fn anchors() -> &'static [TrustAnchor<'static>] {
    static ANCHORS: OnceLock<Vec<TrustAnchor<'static>>> = OnceLock::new();
    ANCHORS.get_or_init(|| {
        tls12::anchors_from_certs(&[CertificateDer::from(FAKE_CA_DER.to_vec())]).unwrap_or_default()
    })
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 34 {
        return;
    }
    let scalar: [u8; 32] = match data[..32].try_into() {
        Ok(s) => s,
        Err(_) => return,
    };
    let split = u16::from_be_bytes([data[32], data[33]]) as usize;
    let rest = &data[34..];
    let at = split.min(rest.len());
    let (c2s, s2c) = rest.split_at(at);
    let stmt = match (Content {
        host: "test-server.io".into(),
        binding: binding(
            "00112233445566778899aabbccddeeff",
            "0123456789abcdef0123456789abcdef",
        ),
    })
    .statement()
    {
        Ok(stmt) => stmt,
        Err(_) => return,
    };
    let _ = black_box(tls12::verify_with_anchors(
        c2s,
        s2c,
        &scalar,
        &stmt,
        anchors(),
        UnixTime::since_unix_epoch(Duration::from_secs(1_760_000_000)),
    ));
});
