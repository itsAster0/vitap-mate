use std::collections::BTreeMap;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use vmate_domain::pack_state::{MAX_ARCHIVE_BYTES, PackManifest};
use vmate_script::{LocalBytecode, PackSource, Vm, VmProfile};

use super::{PackError, PackToml, decode_pack_archive, parse_pack_toml, to_pack_source};

pub type KeyRing = BTreeMap<String, VerifyingKey>;
pub(super) const MAX_MANIFEST_BYTES: usize = 16 * 1024;
pub(super) const SIGNATURE_BYTES_B64: usize = 88;

pub struct VerifiedPack {
    pub manifest: PackManifest,
    pub toml: PackToml,
    pub source: PackSource,
    pub bytecode: BTreeMap<String, LocalBytecode>,
}

#[cfg(test)]
pub(super) fn sign_manifest(json: &str, key: &ed25519_dalek::SigningKey) -> String {
    use ed25519_dalek::Signer;
    STANDARD.encode(key.sign(json.as_bytes()).to_bytes())
}

pub(super) fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(super) fn unpack(bytes: &[u8]) -> Result<(PackToml, PackSource), PackError> {
    let files = decode_pack_archive(bytes)?;
    let raw = files.get("pack.toml").ok_or(PackError::Toml)?;
    let toml = parse_pack_toml(std::str::from_utf8(raw).map_err(|_| PackError::Toml)?)?;
    let source = to_pack_source(&files)?;
    if toml.entries.values().any(|path| source.get(path).is_none()) {
        return Err(PackError::Toml);
    }
    Ok((toml, source))
}

// Recheck signed bytes on boot too. A damaged state file must never authorize arbitrary source.
pub(super) fn verify_archive(
    manifest_json: &str,
    sig_b64: &str,
    archive_bytes: &[u8],
    keys: &KeyRing,
    engine_api: u32,
    engine_version: u32,
) -> Result<(PackManifest, PackToml, PackSource), PackError> {
    if archive_bytes.len() as u64 > MAX_ARCHIVE_BYTES || manifest_json.len() > MAX_MANIFEST_BYTES {
        return Err(PackError::Limit);
    }
    let manifest: PackManifest =
        serde_json::from_str(manifest_json).map_err(|_| PackError::Manifest)?;
    if manifest.archive_bytes != archive_bytes.len() as u64
        || manifest.archive_sha256 != digest(archive_bytes)
    {
        return Err(PackError::Digest);
    }
    let key = keys.get(&manifest.key_id).ok_or(PackError::UnknownKey)?;
    if sig_b64.len() != SIGNATURE_BYTES_B64 {
        return Err(PackError::Signature);
    }
    let sig = STANDARD.decode(sig_b64).map_err(|_| PackError::Signature)?;
    let signature = Signature::from_slice(&sig).map_err(|_| PackError::Signature)?;
    key.verify_strict(manifest_json.as_bytes(), &signature)
        .map_err(|_| PackError::Signature)?;
    if manifest.schema != 1
        || manifest.api != engine_api
        || manifest.min_engine > engine_version
        || manifest.max_engine.is_some_and(|max| max < engine_version)
    {
        return Err(PackError::Incompatible);
    }
    let (toml, source) = unpack(archive_bytes)?;
    if toml.id != manifest.pack_id
        || toml.version != manifest.version
        || toml.api != manifest.api
        || toml.min_engine != manifest.min_engine
    {
        return Err(PackError::Manifest);
    }
    Ok((manifest, toml, source))
}

pub fn verify_staged_pack(
    manifest_json: &str,
    sig_b64: &str,
    archive_bytes: &[u8],
    keys: &KeyRing,
    engine_api: u32,
    engine_version: u32,
) -> Result<VerifiedPack, PackError> {
    let (manifest, toml, source) = verify_archive(
        manifest_json,
        sig_b64,
        archive_bytes,
        keys,
        engine_api,
        engine_version,
    )?;
    // The compiler accepts only checked text. No VM instructions or host callbacks run here.
    let mut remaining = VmProfile::SmokeTest.memory_limit();
    let mut bytecode = BTreeMap::new();
    for path in source.paths() {
        let module = source.get(path).ok_or(PackError::Archive)?;
        let compiled =
            Vm::compile_to_bytecode(module).map_err(|_| PackError::Module(path.to_owned()))?;
        remaining = remaining
            .checked_sub(compiled.as_bytes().len())
            .ok_or(PackError::Limit)?;
        bytecode.insert(path.to_owned(), compiled);
    }
    Ok(VerifiedPack {
        manifest,
        toml,
        source,
        bytecode,
    })
}
