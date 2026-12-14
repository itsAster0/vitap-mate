//! Minimal pure-Rust `rustls::crypto::CryptoProvider` and WebPKI signature verifiers for
//! `wasm32-unknown-unknown` (where `ring` cannot compile).
//!
//! Implements only what Burn-After-Proving needs:
//! - TLS 1.2 cipher suite `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` (AES-128-GCM + SHA-256 + HMAC-SHA256 PRF)
//! - X.509 / TLS 1.2 signature verification for RSA PKCS#1 v1.5 (SHA-256/384/512), RSA-PSS
//!   (SHA-256/384/512), and ECDSA P-256 / P-384 (SHA-256/384)
//! - `getrandom` randomness (`wasm_js` on wasm32)
//! - `WasmTimeProvider` backed by `web_time::SystemTime` (`Date.now()` in browsers/workers)

use std::sync::Arc;

use aes_gcm::{
    AeadInOut, Aes128Gcm, KeyInit as AeadKeyInit, Nonce as AesNonce, Tag as AesTag,
    aead::consts::U16,
};
use hmac::{Hmac, KeyInit as MacKeyInit, Mac};
use p256::ecdsa::signature::hazmat::PrehashVerifier as P256PrehashVerifier;
use p384::ecdsa::signature::hazmat::PrehashVerifier as P384PrehashVerifier;
use rsa::{
    PublicKey as RsaPublicKey, pkcs1::DecodeRsaPublicKey, pkcs1v15, pss,
    signature::Verifier as RsaVerifier, traits::PublicKeyParts,
};
use rustls::{
    CipherSuite, SignatureScheme, SupportedCipherSuite,
    crypto::{
        CipherSuiteCommon, CryptoProvider, GetRandomFailed, KeyExchangeAlgorithm, KeyProvider,
        SecureRandom, WebPkiSupportedAlgorithms,
        cipher::{
            self, AeadKey, InboundOpaqueMessage, InboundPlainMessage, KeyBlockShape,
            MessageDecrypter, MessageEncrypter, OutboundOpaqueMessage, OutboundPlainMessage,
            PrefixedPayload, Tls12AeadAlgorithm,
        },
        hash, hmac as rustls_hmac, tls12,
    },
    pki_types::{
        AlgorithmIdentifier, InvalidSignature, PrivateKeyDer, SignatureVerificationAlgorithm,
        alg_id,
    },
};
use sha2::{Digest, Sha256, Sha384, Sha512};
use zeroize::Zeroizing;

const TLS12_GCM_EXPLICIT_NONCE_LEN: usize = 8;
const TLS12_GCM_TAG_LEN: usize = 16;
const TLS12_GCM_OVERHEAD: usize = TLS12_GCM_EXPLICIT_NONCE_LEN + TLS12_GCM_TAG_LEN;

const MIN_RSA_MODULUS_BITS: usize = 2048;
const MAX_RSA_MODULUS_BITS: usize = 8192;

const TLS12_RSA_SCHEMES: [SignatureScheme; 6] = [
    SignatureScheme::RSA_PKCS1_SHA256,
    SignatureScheme::RSA_PKCS1_SHA384,
    SignatureScheme::RSA_PKCS1_SHA512,
    SignatureScheme::RSA_PSS_SHA256,
    SignatureScheme::RSA_PSS_SHA384,
    SignatureScheme::RSA_PSS_SHA512,
];

/// Builds a pure-Rust `CryptoProvider` pinned to `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256`.
/// Callers set `kx_groups` (e.g. `&CAPTURE_P256`).
pub(crate) fn provider() -> CryptoProvider {
    CryptoProvider {
        cipher_suites: vec![TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256],
        kx_groups: Vec::new(),
        signature_verification_algorithms: SIGNATURE_ALGORITHMS,
        secure_random: &GetRandom,
        key_provider: &NoClientAuthKeys,
    }
}

pub(crate) const TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256: SupportedCipherSuite =
    SupportedCipherSuite::Tls12(&rustls::Tls12CipherSuite {
        common: CipherSuiteCommon {
            suite: CipherSuite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
            hash_provider: &Sha256Hash,
            confidentiality_limit: 1 << 23,
        },
        kx: KeyExchangeAlgorithm::ECDHE,
        sign: &TLS12_RSA_SCHEMES,
        aead_alg: &Tls12Aes128Gcm,
        prf_provider: &tls12::PrfUsingHmac(&HmacSha256Provider),
    });

/// Browser/worker `TimeProvider` backed by `web_time::SystemTime` so `rustls` never calls
/// `std::time::SystemTime::now()` (which panics on `wasm32-unknown-unknown`).
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub(crate) struct WasmTimeProvider;

#[cfg(target_arch = "wasm32")]
impl rustls::time_provider::TimeProvider for WasmTimeProvider {
    fn current_time(&self) -> Option<rustls::pki_types::UnixTime> {
        let dur = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .ok()?;
        Some(rustls::pki_types::UnixTime::since_unix_epoch(dur))
    }
}

#[derive(Debug)]
struct GetRandom;

impl SecureRandom for GetRandom {
    fn fill(&self, buf: &mut [u8]) -> Result<(), GetRandomFailed> {
        getrandom::fill(buf).map_err(|_| GetRandomFailed)
    }
}

#[derive(Debug)]
struct NoClientAuthKeys;

impl KeyProvider for NoClientAuthKeys {
    fn load_private_key(
        &self,
        _key_der: PrivateKeyDer<'static>,
    ) -> Result<Arc<dyn rustls::sign::SigningKey>, rustls::Error> {
        Err(rustls::Error::General(
            "client authentication is not supported by vtop-proof".into(),
        ))
    }
}

// --- SHA-256 hash provider ---

#[derive(Debug)]
struct Sha256Hash;

impl hash::Hash for Sha256Hash {
    fn start(&self) -> Box<dyn hash::Context> {
        Box::new(Sha256Context(Sha256::new()))
    }

    fn hash(&self, data: &[u8]) -> hash::Output {
        let digest = Sha256::digest(data);
        hash::Output::new(digest.as_slice())
    }

    fn output_len(&self) -> usize {
        32
    }

    fn algorithm(&self) -> hash::HashAlgorithm {
        hash::HashAlgorithm::SHA256
    }
}

struct Sha256Context(Sha256);

impl hash::Context for Sha256Context {
    fn fork_finish(&self) -> hash::Output {
        let digest = self.0.clone().finalize();
        hash::Output::new(digest.as_slice())
    }

    fn fork(&self) -> Box<dyn hash::Context> {
        Box::new(Self(self.0.clone()))
    }

    fn finish(self: Box<Self>) -> hash::Output {
        let digest = self.0.finalize();
        hash::Output::new(digest.as_slice())
    }

    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
}

// --- HMAC-SHA256 provider ---

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug)]
struct HmacSha256Provider;

impl rustls_hmac::Hmac for HmacSha256Provider {
    fn with_key(&self, key: &[u8]) -> Box<dyn rustls_hmac::Key> {
        // Pre-normalize arbitrary-length keys to SHA-256's 64-byte block per RFC 2104 so
        // `KeyInit::new` is infallible (zero unwrap/expect).
        let mut block = Zeroizing::new([0u8; 64]);
        if key.len() > block.len() {
            let hashed = Sha256::digest(key);
            if let Some(dst) = block.get_mut(..hashed.len()) {
                dst.copy_from_slice(hashed.as_slice());
            }
        } else if let Some(dst) = block.get_mut(..key.len()) {
            dst.copy_from_slice(key);
        }
        Box::new(HmacSha256Key(<HmacSha256 as MacKeyInit>::new(
            &(*block).into(),
        )))
    }

    fn hash_output_len(&self) -> usize {
        32
    }
}

struct HmacSha256Key(HmacSha256);

impl rustls_hmac::Key for HmacSha256Key {
    fn sign_concat(&self, first: &[u8], middle: &[&[u8]], last: &[u8]) -> rustls_hmac::Tag {
        let mut ctx = self.0.clone();
        ctx.update(first);
        for chunk in middle {
            ctx.update(chunk);
        }
        ctx.update(last);
        let out = ctx.finalize().into_bytes();
        rustls_hmac::Tag::new(out.as_slice())
    }

    fn tag_len(&self) -> usize {
        32
    }
}

// --- TLS 1.2 AES-128-GCM AEAD ---

#[derive(Debug)]
struct Tls12Aes128Gcm;

impl Tls12AeadAlgorithm for Tls12Aes128Gcm {
    fn encrypter(
        &self,
        key: AeadKey,
        write_iv: &[u8],
        explicit: &[u8],
    ) -> Box<dyn MessageEncrypter> {
        let inner = (|| -> Option<(Aes128Gcm, [u8; 12])> {
            let cipher = <Aes128Gcm as AeadKeyInit>::new_from_slice(key.as_ref()).ok()?;
            let fixed: [u8; 4] = write_iv.try_into().ok()?;
            let exp: [u8; 8] = explicit.try_into().ok()?;
            let mut iv = [0u8; 12];
            iv.get_mut(..4)?.copy_from_slice(&fixed);
            iv.get_mut(4..)?.copy_from_slice(&exp);
            Some((cipher, iv))
        })();
        Box::new(Tls12Aes128GcmEncrypter(inner))
    }

    fn decrypter(&self, dec_key: AeadKey, dec_iv: &[u8]) -> Box<dyn MessageDecrypter> {
        let inner = (|| -> Option<(Aes128Gcm, [u8; 4])> {
            let cipher = <Aes128Gcm as AeadKeyInit>::new_from_slice(dec_key.as_ref()).ok()?;
            let iv: [u8; 4] = dec_iv.try_into().ok()?;
            Some((cipher, iv))
        })();
        Box::new(Tls12Aes128GcmDecrypter(inner))
    }

    fn key_block_shape(&self) -> KeyBlockShape {
        KeyBlockShape {
            enc_key_len: 16,
            fixed_iv_len: 4,
            explicit_nonce_len: TLS12_GCM_EXPLICIT_NONCE_LEN,
        }
    }

    fn extract_keys(
        &self,
        _key: AeadKey,
        _iv: &[u8],
        _explicit: &[u8],
    ) -> Result<rustls::ConnectionTrafficSecrets, cipher::UnsupportedOperationError> {
        Err(cipher::UnsupportedOperationError)
    }
}

struct Tls12Aes128GcmEncrypter(Option<(Aes128Gcm, [u8; 12])>);

impl MessageEncrypter for Tls12Aes128GcmEncrypter {
    fn encrypt(
        &mut self,
        m: OutboundPlainMessage<'_>,
        seq: u64,
    ) -> Result<OutboundOpaqueMessage, rustls::Error> {
        let Some((cipher, base_iv)) = self.0.as_ref() else {
            return Err(rustls::Error::EncryptError);
        };
        let total_len = self.encrypted_payload_len(m.payload.len());
        let mut payload = PrefixedPayload::with_capacity(total_len);

        let nonce = cipher::Nonce::new(&cipher::Iv::new(*base_iv), seq).0;
        let aad = cipher::make_tls12_aad(seq, m.typ, m.version, m.payload.len());
        let explicit = nonce.get(4..).ok_or(rustls::Error::EncryptError)?;
        payload.extend_from_slice(explicit);
        payload.extend_from_chunks(&m.payload);

        let msg_buf = payload
            .as_mut()
            .get_mut(TLS12_GCM_EXPLICIT_NONCE_LEN..)
            .ok_or(rustls::Error::EncryptError)?;
        let tag = cipher
            .encrypt_inout_detached(&AesNonce::from(nonce), &aad, msg_buf.into())
            .map_err(|_| rustls::Error::EncryptError)?;
        payload.extend_from_slice(tag.as_slice());

        Ok(OutboundOpaqueMessage::new(m.typ, m.version, payload))
    }

    fn encrypted_payload_len(&self, payload_len: usize) -> usize {
        payload_len + TLS12_GCM_OVERHEAD
    }
}

struct Tls12Aes128GcmDecrypter(Option<(Aes128Gcm, [u8; 4])>);

impl MessageDecrypter for Tls12Aes128GcmDecrypter {
    fn decrypt<'a>(
        &mut self,
        mut m: InboundOpaqueMessage<'a>,
        seq: u64,
    ) -> Result<InboundPlainMessage<'a>, rustls::Error> {
        let Some((cipher, fixed_iv)) = self.0.as_ref() else {
            return Err(rustls::Error::DecryptError);
        };
        let pt_len = m
            .payload
            .len()
            .checked_sub(TLS12_GCM_OVERHEAD)
            .ok_or(rustls::Error::DecryptError)?;

        let mut nonce = [0u8; 12];
        nonce
            .get_mut(..4)
            .ok_or(rustls::Error::DecryptError)?
            .copy_from_slice(fixed_iv);
        let explicit = m
            .payload
            .get(..TLS12_GCM_EXPLICIT_NONCE_LEN)
            .ok_or(rustls::Error::DecryptError)?;
        nonce
            .get_mut(4..)
            .ok_or(rustls::Error::DecryptError)?
            .copy_from_slice(explicit);

        let aad = cipher::make_tls12_aad(seq, m.typ, m.version, pt_len);

        {
            let body = m
                .payload
                .get_mut(TLS12_GCM_EXPLICIT_NONCE_LEN..)
                .ok_or(rustls::Error::DecryptError)?;
            let (msg, tag_bytes) = body
                .split_at_mut_checked(pt_len)
                .ok_or(rustls::Error::DecryptError)?;
            let tag =
                AesTag::<U16>::try_from(&*tag_bytes).map_err(|_| rustls::Error::DecryptError)?;
            cipher
                .decrypt_inout_detached(&AesNonce::from(nonce), &aad, msg.into(), &tag)
                .map_err(|_| rustls::Error::DecryptError)?;
        }

        m.payload.rotate_left(TLS12_GCM_EXPLICIT_NONCE_LEN);
        m.payload.truncate(pt_len);
        Ok(m.into_plain_message())
    }
}

// --- WebPKI / TLS 1.2 signature verification (RSA PKCS#1, RSA-PSS, ECDSA P-256 & P-384) ---

fn parse_rsa_public_key(public_key: &[u8]) -> Result<RsaPublicKey, InvalidSignature> {
    let pk = RsaPublicKey::from_pkcs1_der(public_key).map_err(|_| InvalidSignature)?;
    let bits = usize::try_from(pk.n().bit_width()).map_err(|_| InvalidSignature)?;
    if !(MIN_RSA_MODULUS_BITS..=MAX_RSA_MODULUS_BITS).contains(&bits) {
        return Err(InvalidSignature);
    }
    Ok(pk)
}

macro_rules! impl_rsa_verifier {
    ($struct_name:ident, $const_name:ident, $sig_alg_id:expr, $key_ty:ty, $sig_ty:ty) => {
        #[derive(Debug)]
        struct $struct_name;

        impl SignatureVerificationAlgorithm for $struct_name {
            fn public_key_alg_id(&self) -> AlgorithmIdentifier {
                alg_id::RSA_ENCRYPTION
            }

            fn signature_alg_id(&self) -> AlgorithmIdentifier {
                $sig_alg_id
            }

            fn verify_signature(
                &self,
                public_key: &[u8],
                message: &[u8],
                signature: &[u8],
            ) -> Result<(), InvalidSignature> {
                let pk = parse_rsa_public_key(public_key)?;
                let sig = <$sig_ty>::try_from(signature).map_err(|_| InvalidSignature)?;
                <$key_ty>::new(pk)
                    .verify(message, &sig)
                    .map_err(|_| InvalidSignature)
            }
        }

        const $const_name: &dyn SignatureVerificationAlgorithm = &$struct_name;
    };
}

impl_rsa_verifier!(
    RsaPkcs1Sha256,
    RSA_PKCS1_SHA256,
    alg_id::RSA_PKCS1_SHA256,
    pkcs1v15::VerifyingKey<Sha256>,
    pkcs1v15::Signature
);
impl_rsa_verifier!(
    RsaPkcs1Sha384,
    RSA_PKCS1_SHA384,
    alg_id::RSA_PKCS1_SHA384,
    pkcs1v15::VerifyingKey<Sha384>,
    pkcs1v15::Signature
);
impl_rsa_verifier!(
    RsaPkcs1Sha512,
    RSA_PKCS1_SHA512,
    alg_id::RSA_PKCS1_SHA512,
    pkcs1v15::VerifyingKey<Sha512>,
    pkcs1v15::Signature
);
impl_rsa_verifier!(
    RsaPssSha256,
    RSA_PSS_SHA256,
    alg_id::RSA_PSS_SHA256,
    pss::VerifyingKey<Sha256>,
    pss::Signature
);
impl_rsa_verifier!(
    RsaPssSha384,
    RSA_PSS_SHA384,
    alg_id::RSA_PSS_SHA384,
    pss::VerifyingKey<Sha384>,
    pss::Signature
);
impl_rsa_verifier!(
    RsaPssSha512,
    RSA_PSS_SHA512,
    alg_id::RSA_PSS_SHA512,
    pss::VerifyingKey<Sha512>,
    pss::Signature
);

macro_rules! impl_ecdsa_verifier {
    (
        $struct_name:ident,
        $const_name:ident,
        $pub_alg_id:expr,
        $sig_alg_id:expr,
        $verifying_key:ty,
        $der_sig:ty,
        $prehash_trait:ident,
        $hash:ty
    ) => {
        #[derive(Debug)]
        struct $struct_name;

        impl SignatureVerificationAlgorithm for $struct_name {
            fn public_key_alg_id(&self) -> AlgorithmIdentifier {
                $pub_alg_id
            }

            fn signature_alg_id(&self) -> AlgorithmIdentifier {
                $sig_alg_id
            }

            fn verify_signature(
                &self,
                public_key: &[u8],
                message: &[u8],
                signature: &[u8],
            ) -> Result<(), InvalidSignature> {
                let sig = <$der_sig>::from_bytes(signature).map_err(|_| InvalidSignature)?;
                let vk =
                    <$verifying_key>::from_sec1_bytes(public_key).map_err(|_| InvalidSignature)?;
                let digest = <$hash>::digest(message);
                <$verifying_key as $prehash_trait<$der_sig>>::verify_prehash(&vk, &digest, &sig)
                    .map_err(|_| InvalidSignature)
            }
        }

        const $const_name: &dyn SignatureVerificationAlgorithm = &$struct_name;
    };
}

impl_ecdsa_verifier!(
    EcdsaP256Sha256,
    ECDSA_P256_SHA256,
    alg_id::ECDSA_P256,
    alg_id::ECDSA_SHA256,
    p256::ecdsa::VerifyingKey,
    p256::ecdsa::DerSignature,
    P256PrehashVerifier,
    Sha256
);
impl_ecdsa_verifier!(
    EcdsaP256Sha384,
    ECDSA_P256_SHA384,
    alg_id::ECDSA_P256,
    alg_id::ECDSA_SHA384,
    p256::ecdsa::VerifyingKey,
    p256::ecdsa::DerSignature,
    P256PrehashVerifier,
    Sha384
);
impl_ecdsa_verifier!(
    EcdsaP384Sha256,
    ECDSA_P384_SHA256,
    alg_id::ECDSA_P384,
    alg_id::ECDSA_SHA256,
    p384::ecdsa::VerifyingKey,
    p384::ecdsa::DerSignature,
    P384PrehashVerifier,
    Sha256
);
impl_ecdsa_verifier!(
    EcdsaP384Sha384,
    ECDSA_P384_SHA384,
    alg_id::ECDSA_P384,
    alg_id::ECDSA_SHA384,
    p384::ecdsa::VerifyingKey,
    p384::ecdsa::DerSignature,
    P384PrehashVerifier,
    Sha384
);

pub(crate) const SIGNATURE_ALGORITHMS: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: &[
        ECDSA_P256_SHA256,
        ECDSA_P256_SHA384,
        ECDSA_P384_SHA256,
        ECDSA_P384_SHA384,
        RSA_PKCS1_SHA256,
        RSA_PKCS1_SHA384,
        RSA_PKCS1_SHA512,
        RSA_PSS_SHA256,
        RSA_PSS_SHA384,
        RSA_PSS_SHA512,
    ],
    mapping: &[
        (
            SignatureScheme::ECDSA_NISTP384_SHA384,
            &[ECDSA_P384_SHA384, ECDSA_P256_SHA384],
        ),
        (
            SignatureScheme::ECDSA_NISTP256_SHA256,
            &[ECDSA_P256_SHA256, ECDSA_P384_SHA256],
        ),
        (SignatureScheme::RSA_PKCS1_SHA256, &[RSA_PKCS1_SHA256]),
        (SignatureScheme::RSA_PKCS1_SHA384, &[RSA_PKCS1_SHA384]),
        (SignatureScheme::RSA_PKCS1_SHA512, &[RSA_PKCS1_SHA512]),
        (SignatureScheme::RSA_PSS_SHA256, &[RSA_PSS_SHA256]),
        (SignatureScheme::RSA_PSS_SHA384, &[RSA_PSS_SHA384]),
        (SignatureScheme::RSA_PSS_SHA512, &[RSA_PSS_SHA512]),
    ],
};

/// Maps a TLS 1.2 `ServerKeyExchange` RSA signature scheme wire ID to its pure-Rust verifier.
pub(crate) fn ske_rsa_alg(sig_scheme: u16) -> Option<&'static dyn SignatureVerificationAlgorithm> {
    match sig_scheme {
        0x0401 => Some(RSA_PKCS1_SHA256),
        0x0501 => Some(RSA_PKCS1_SHA384),
        0x0601 => Some(RSA_PKCS1_SHA512),
        0x0804 => Some(RSA_PSS_SHA256),
        0x0805 => Some(RSA_PSS_SHA384),
        0x0806 => Some(RSA_PSS_SHA512),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use p256::ecdsa::signature::hazmat::PrehashSigner as P256PrehashSigner;
    use p384::ecdsa::signature::hazmat::PrehashSigner as P384PrehashSigner;
    use rustls::crypto::hmac::Hmac as _;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use webpki::{EndEntityCert, KeyUsage, anchor_from_trusted_cert};

    use super::*;

    #[test]
    fn hmac_sha256_matches_rfc2104_for_short_exact_and_long_keys() {
        for key in [b"short-key".as_slice(), &[0xabu8; 64], &[0xcdu8; 96]] {
            let expected = {
                let mut mac = <HmacSha256 as MacKeyInit>::new_from_slice(key).unwrap();
                mac.update(b"first");
                mac.update(b"mid1");
                mac.update(b"mid2");
                mac.update(b"last");
                mac.finalize().into_bytes()
            };
            let actual = HmacSha256Provider.with_key(key).sign_concat(
                b"first",
                &[b"mid1", b"mid2"],
                b"last",
            );
            assert_eq!(actual.as_ref(), expected.as_slice());
        }
    }

    #[test]
    fn rsa_cert_chain_and_ske_scheme_table_work() {
        let ca = CertificateDer::from(include_bytes!("../assets/fake/ca.der").as_slice());
        let leaf = CertificateDer::from(include_bytes!("../assets/fake/server.der").as_slice());
        let anchor = anchor_from_trusted_cert(&ca).unwrap().to_owned();
        let ee = EndEntityCert::try_from(&leaf).unwrap();
        let now = UnixTime::since_unix_epoch(Duration::from_secs(1_760_000_000));
        ee.verify_for_usage(
            SIGNATURE_ALGORITHMS.all,
            &[anchor],
            &[],
            now,
            KeyUsage::server_auth(),
            None,
            None,
        )
        .expect("pure-Rust RSA verifier should validate fake-vtop cert chain");
        let name = ServerName::try_from("test-server.io").unwrap();
        ee.verify_is_valid_for_subject_name(&name).unwrap();

        for scheme in [0x0401, 0x0501, 0x0601, 0x0804, 0x0805, 0x0806] {
            assert!(
                ske_rsa_alg(scheme).is_some(),
                "missing scheme 0x{scheme:04x}"
            );
        }
        for unsupported in [0x0201, 0x0403, 0x0503, 0x0000] {
            assert!(ske_rsa_alg(unsupported).is_none());
        }
    }

    #[test]
    fn ecdsa_p256_and_p384_verifiers_accept_valid_and_reject_tampered() {
        let msg = b"vtop-proof pure-rust ecdsa test";
        let tampered = b"vtop-proof pure-rust ecdsa TAMPERED";

        // P-256 + SHA-256 and SHA-384
        let sk256 = p256::ecdsa::SigningKey::from_slice(&[0x42u8; 32]).unwrap();
        let pk256 = sk256.verifying_key().to_encoded_point(false);

        let d256 = Sha256::digest(msg);
        let sig256_sha256: p256::ecdsa::Signature = sk256.sign_prehash(&d256).unwrap();
        let der256_sha256 = sig256_sha256.to_der();
        assert!(
            ECDSA_P256_SHA256
                .verify_signature(pk256.as_bytes(), msg, der256_sha256.as_bytes())
                .is_ok()
        );
        assert!(
            ECDSA_P256_SHA256
                .verify_signature(pk256.as_bytes(), tampered, der256_sha256.as_bytes())
                .is_err()
        );

        let d384 = Sha384::digest(msg);
        let sig256_sha384: p256::ecdsa::Signature = sk256.sign_prehash(&d384).unwrap();
        let der256_sha384 = sig256_sha384.to_der();
        assert!(
            ECDSA_P256_SHA384
                .verify_signature(pk256.as_bytes(), msg, der256_sha384.as_bytes())
                .is_ok()
        );
        assert!(
            ECDSA_P256_SHA384
                .verify_signature(pk256.as_bytes(), tampered, der256_sha384.as_bytes())
                .is_err()
        );

        // P-384 + SHA-256 and SHA-384
        let sk384 = p384::ecdsa::SigningKey::from_bytes(&[0x33u8; 48].into()).unwrap();
        let pk384 = sk384.verifying_key().to_sec1_point(false);

        let sig384_sha256: p384::ecdsa::Signature = sk384.sign_prehash(&d256).unwrap();
        let der384_sha256 = sig384_sha256.to_der();
        assert!(
            ECDSA_P384_SHA256
                .verify_signature(pk384.as_bytes(), msg, der384_sha256.as_bytes())
                .is_ok()
        );
        assert!(
            ECDSA_P384_SHA256
                .verify_signature(pk384.as_bytes(), tampered, der384_sha256.as_bytes())
                .is_err()
        );

        let sig384_sha384: p384::ecdsa::Signature = sk384.sign_prehash(&d384).unwrap();
        let der384_sha384 = sig384_sha384.to_der();
        assert!(
            ECDSA_P384_SHA384
                .verify_signature(pk384.as_bytes(), msg, der384_sha384.as_bytes())
                .is_ok()
        );
        assert!(
            ECDSA_P384_SHA384
                .verify_signature(pk384.as_bytes(), tampered, der384_sha384.as_bytes())
                .is_err()
        );
    }

    #[test]
    fn key_provider_rejects_client_auth_keys() {
        let res = NoClientAuthKeys.load_private_key(PrivateKeyDer::Pkcs8(vec![0u8; 4].into()));
        assert!(res.is_err());
    }
}
