//! What VITian's app encrypts: AES-128-CBC for bodies (its key ships in the app, so it hides
//! nothing) and RSA-1024 with PKCS#1 v1.5 padding for the credentials and each request's
//! `S-KEY-USER`.

use aes::Aes128;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use vtop_proto::dates::{DAY_MS, iso_date};

use crate::VitianError;

const AES_KEY: &[u8; 16] = b"Da&%TbyFUC5Ku6wr";
const AES_IV: &[u8; 16] = b"P2x4y@9bJCm9vD8Z";

const RSA_BYTES: usize = 128;
/// `0x00 0x02`, at least 8 random bytes, `0x00`.
const RSA_OVERHEAD: usize = 11;
/// The exponent is 65537: this many squarings, then one multiplication.
const RSA_SQUARINGS: usize = 16;
/// The modulus of VITian's public key, big-endian.
const RSA_N: [u8; RSA_BYTES] = [
    0xad, 0x33, 0xf9, 0x1d, 0x6d, 0x37, 0xd5, 0x05, 0x6d, 0x03, 0x19, 0x86, 0x53, 0xf1, 0x24, 0x37,
    0x59, 0xec, 0x39, 0x9b, 0x2e, 0xfb, 0x63, 0x0c, 0x06, 0xf8, 0xcd, 0xe1, 0x9b, 0x0b, 0x1e, 0x3c,
    0x2f, 0xe0, 0x21, 0xde, 0xb5, 0x62, 0xbc, 0x5e, 0x40, 0x2d, 0x79, 0x6e, 0xa0, 0x99, 0x86, 0x09,
    0x4c, 0x4d, 0x67, 0xba, 0xa0, 0x27, 0x7b, 0x2f, 0x71, 0x35, 0x13, 0x9f, 0x67, 0x95, 0x23, 0xca,
    0xad, 0x7c, 0x8b, 0xc6, 0xbd, 0x6c, 0xf2, 0x48, 0x98, 0xec, 0xf3, 0xd5, 0x69, 0xf4, 0xa7, 0x47,
    0xe6, 0xf4, 0x73, 0xbc, 0x9f, 0x16, 0x3f, 0x59, 0x66, 0xc6, 0xc3, 0xfc, 0x55, 0x80, 0xf2, 0xec,
    0xc0, 0x77, 0xf9, 0x85, 0x19, 0x9f, 0x0f, 0x04, 0x9a, 0xd2, 0x76, 0x8f, 0x1a, 0x86, 0x40, 0xf7,
    0xa8, 0x8d, 0x8a, 0x79, 0x4a, 0x49, 0x9e, 0xfe, 0x45, 0x0e, 0xf3, 0x78, 0x40, 0xca, 0x7f, 0x91,
];

/// AES-128-CBC with PKCS#7 padding, in Base64.
pub fn aes_encrypt(plain: &str) -> Result<String, VitianError> {
    let sealed = cbc::Encryptor::<Aes128>::new(AES_KEY.into(), AES_IV.into())
        .encrypt_padded_vec::<Pkcs7>(plain.as_bytes());
    Ok(STANDARD.encode(sealed))
}

/// Undoes [`aes_encrypt`]; spaces around the Base64 are ignored.
pub fn aes_decrypt(b64_ct: &str) -> Result<String, VitianError> {
    let sealed = STANDARD
        .decode(b64_ct.trim())
        .map_err(|_| VitianError::Decrypt)?;
    let plain = cbc::Decryptor::<Aes128>::new(AES_KEY.into(), AES_IV.into())
        .decrypt_padded_vec::<Pkcs7>(&sealed)
        .map_err(|_| VitianError::Decrypt)?;
    String::from_utf8(plain).map_err(|_| VitianError::Decrypt)
}

/// A 1024-bit number, least significant word first.
type Limbs = [u32; RSA_BYTES / 4];

fn limbs(bytes: &[u8; RSA_BYTES]) -> Limbs {
    let mut out = Limbs::default();
    for (limb, word) in out.iter_mut().zip(bytes.as_chunks::<4>().0.iter().rev()) {
        *limb = u32::from_be_bytes(*word);
    }
    out
}

/// `a + b mod n`, for `a` and `b` below `n`.
fn add_mod(a: &Limbs, b: &Limbs, n: &Limbs) -> Limbs {
    let (mut sum, mut carry) = (Limbs::default(), false);
    for ((out, &x), &y) in sum.iter_mut().zip(a).zip(b) {
        (*out, carry) = x.carrying_add(y, carry);
    }
    let (mut less, mut borrow) = (Limbs::default(), false);
    for ((out, &x), &y) in less.iter_mut().zip(&sum).zip(n) {
        (*out, borrow) = x.borrowing_sub(y, borrow);
    }
    if carry || !borrow { less } else { sum }
}

/// `a * b mod n` by doubling and adding. Slower than Montgomery's way, but a request needs only
/// 17 of these, and it keeps a big-integer crate out of the app.
fn mul_mod(a: &Limbs, b: &Limbs, n: &Limbs) -> Limbs {
    let mut product = Limbs::default();
    for word in b.iter().rev() {
        for bit in (0..u32::BITS).rev() {
            product = add_mod(&product, &product, n);
            if (word >> bit) & 1 == 1 {
                product = add_mod(&product, a, n);
            }
        }
    }
    product
}

/// RSA with PKCS#1 v1.5 (type 2) padding for VITian's key, in Base64.
pub fn rsa_encrypt_pkcs1v15(plain: &[u8]) -> Result<String, VitianError> {
    rsa_encrypt_pkcs1v15_with_rng(plain, |bytes| {
        getrandom::fill(bytes).map_err(|_| VitianError::Random)
    })
}

/// [`rsa_encrypt_pkcs1v15`] with the padding's bytes from `fill`, which is asked again for each
/// zero it gives.
pub fn rsa_encrypt_pkcs1v15_with_rng(
    plain: &[u8],
    mut fill: impl FnMut(&mut [u8]) -> Result<(), VitianError>,
) -> Result<String, VitianError> {
    let pad = (RSA_BYTES - RSA_OVERHEAD)
        .checked_sub(plain.len())
        .ok_or(VitianError::TooLong)?
        + 8;
    let mut padding = vec![0; pad];
    fill(&mut padding)?;
    for byte in &mut padding {
        while *byte == 0 {
            fill(std::slice::from_mut(byte))?;
        }
    }
    let block = [&[0, 2], padding.as_slice(), &[0], plain].concat();
    let block = block
        .first_chunk::<RSA_BYTES>()
        .ok_or(VitianError::TooLong)?;

    let (message, n) = (limbs(block), limbs(&RSA_N));
    let mut power = message;
    for _ in 0..RSA_SQUARINGS {
        power = mul_mod(&power, &power, &n);
    }
    power = mul_mod(&power, &message, &n);
    let sealed: Vec<u8> = power.iter().rev().flat_map(|w| w.to_be_bytes()).collect();
    Ok(STANDARD.encode(sealed))
}

/// Unix ms as Dart prints a UTC `DateTime`: `2026-12-07 15:30:12.123000Z`.
pub fn format_utc_timestamp(unix_ms: i64) -> String {
    let ms = unix_ms.rem_euclid(DAY_MS);
    let secs = ms / 1_000;
    format!(
        "{} {:02}:{:02}:{:02}.{:03}000Z",
        iso_date(unix_ms.div_euclid(DAY_MS)),
        secs / 3_600,
        secs / 60 % 60,
        secs % 60,
        ms % 1_000,
    )
}

/// Default `User-Agent` of Dart's `dart:io` HTTP client, matching VITian's Flutter runtime so
/// requests never fall back to the host HTTP stack's default (e.g. `packageName/versionName`).
pub const USER_AGENT: &str = "Dart/3.10 (dart:io)";

/// The headers of every request. `api_key` is empty and `reg_no` none until `submitOtp` succeeds.
pub fn build_headers(
    now_ms: i64,
    api_key: &str,
    reg_no: Option<&str>,
) -> Result<Vec<(String, String)>, VitianError> {
    let user = format!(
        "{}|{}|vitian",
        format_utc_timestamp(now_ms),
        reg_no.unwrap_or("null")
    );
    Ok(vec![
        (
            "content-type".into(),
            "application/json; charset=UTF-8".into(),
        ),
        ("user-agent".into(), USER_AGENT.into()),
        ("S-API-KEY".into(), api_key.into()),
        ("S-KEY-USER".into(), rsa_encrypt_pkcs1v15(user.as_bytes())?),
    ])
}

/// What [`encrypt_credentials`] encrypts. VITian refuses a username in lower case, which VTOP
/// takes; the password stays as typed.
fn credentials(username: &str, password: &str) -> String {
    format!("{}:{password}", username.trim().to_ascii_uppercase())
}

/// The `userEnc` field of a sign-in.
pub fn encrypt_credentials(username: &str, password: &str) -> Result<String, VitianError> {
    rsa_encrypt_pkcs1v15(credentials(username, password).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The public key as VITian's app carries it (`VITIAN_API_COMPLETE.md`, 2.2).
    const SPKI: &str = "MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQCtM/kdbTfVBW0DGYZT8SQ3Wew5\
                        my77YwwG+M3hmwsePC/gId61YrxeQC15bqCZhglMTWe6oCd7L3E1E59nlSPKrXyL\
                        xr1s8kiY7PPVafSnR+b0c7yfFj9ZZsbD/FWA8uzAd/mFGZ8PBJrSdo8ahkD3qI2K\
                        eUpJnv5FDvN4QMp/kQIDAQAB";

    #[test]
    fn key_is_the_apps_public_key() {
        let der = STANDARD.decode(SPKI).unwrap();
        // ... INTEGER (129 bytes, led by a zero) n, INTEGER (3 bytes) e.
        let (rest, e) = der.split_last_chunk::<5>().unwrap();
        assert_eq!(e, &[0x02, 0x03, 0x01, 0x00, 0x01]);
        assert_eq!((1 << RSA_SQUARINGS) + 1, 0x01_00_01);
        let (head, n) = rest.split_last_chunk::<RSA_BYTES>().unwrap();
        assert!(head.ends_with(&[0x02, 0x81, 0x81, 0x00]));
        assert_eq!(n, &RSA_N);
    }

    /// The answers are `pow(m, 65537, n)` in Python.
    #[test]
    fn rsa_matches_known_answers() {
        for (pad, sealed) in [
            (
                0xa5,
                "eM5ofmGrbkQV088cSTUPgy38C0yZMMpHHUY+tvBh1KR8b195JYYkpCc/cH0NjAMJUYExvHXi8TaS3/cMw68ceJXLqjcdwmRPWW4H2asrIQxZdQHmL38PdINzb05RZJGDSGexy4rTcApkgNz/vZb1rUEh57ZyaGAxRkCQqg9Qztc=",
            ),
            (
                0xff,
                "bTA/MXvmwbTpEZ5wfDSNfwrjYDkNL/ikw12pSpheEowzT7DOk3w/MQv9DNt0SNGrMIlQ732IcR9Bddm7jlxRg5e3KV/Tk9XqISGb/ic6/0N+d36XXWZRvnLqF4zayTK7YtIyy93VajiX5mMi7dWaXIqkG6wG+NkplVEDAGksPx8=",
            ),
        ] {
            // Zeros on the first call must be asked for again.
            let mut asked = 0;
            let got = rsa_encrypt_pkcs1v15_with_rng(b"23BCE0000:Pass:word", |bytes| {
                bytes.fill(if asked == 0 { 0 } else { pad });
                asked += 1;
                Ok(())
            });
            assert_eq!(got.as_deref(), Ok(sealed));
        }
    }

    #[test]
    fn rsa_pads_randomly_and_limits_length() {
        let sealed = rsa_encrypt_pkcs1v15(&[7; 117]).unwrap();
        assert_eq!(STANDARD.decode(&sealed).unwrap().len(), RSA_BYTES);
        assert_ne!(rsa_encrypt_pkcs1v15(&[7; 117]).unwrap(), sealed);
        assert_eq!(rsa_encrypt_pkcs1v15(&[7; 118]), Err(VitianError::TooLong));
    }

    /// The sealed texts are from `openssl enc -aes-128-cbc`.
    #[test]
    fn aes_matches_openssl_and_round_trips() {
        for (plain, sealed) in [
            (r#"{"result":"1"}"#, "v2BTCrNrPzbhMN1l+YP1ag=="),
            (
                "0123456789abcdef",
                "/l04qKI6y3u5jo501doW91Z9qCkvUXLXhfCEbI3orvE=",
            ),
        ] {
            assert_eq!(aes_encrypt(plain).as_deref(), Ok(sealed));
            assert_eq!(aes_decrypt(&format!(" {sealed}\r\n")).as_deref(), Ok(plain));
        }
        for plain in ["", "తెలుగు – ünïcode"] {
            assert_eq!(
                aes_decrypt(&aes_encrypt(plain).unwrap()).as_deref(),
                Ok(plain)
            );
        }
        for bad in ["", "<html>", "AAAA", "AAAAAAAAAAAAAAAAAAAAAA=="] {
            assert_eq!(aes_decrypt(bad), Err(VitianError::Decrypt), "{bad}");
        }
    }

    #[test]
    fn timestamps_read_like_darts() {
        assert_eq!(format_utc_timestamp(0), "1970-01-01 00:00:00.000000Z");
        assert_eq!(format_utc_timestamp(-1), "1969-12-31 23:59:59.999000Z");
        assert_eq!(
            format_utc_timestamp(1_796_657_412_123),
            "2026-12-07 15:30:12.123000Z"
        );
    }

    #[test]
    fn headers_and_credentials() {
        let headers = build_headers(0, "key", Some("23BCE0000")).unwrap();
        let names: Vec<&str> = headers.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["content-type", "user-agent", "S-API-KEY", "S-KEY-USER"]
        );
        assert_eq!(headers[1].1, USER_AGENT);
        assert_eq!(headers[2].1, "key");
        assert_eq!(STANDARD.decode(&headers[3].1).unwrap().len(), RSA_BYTES);

        assert_eq!(credentials(" aster.23bce \n", "pA:s "), "ASTER.23BCE:pA:s ");
        assert!(encrypt_credentials("a", "b").is_ok());
    }
}
