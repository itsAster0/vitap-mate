//! Signed A/B script packs. Only the atomic state file selects a runnable OTA slot.

mod archive;
mod manager;
mod verify;

#[cfg(test)]
mod tests;

pub(crate) use archive::decode_with_hash;
pub use archive::{
    PackToml, decode_pack_archive, encode_pack_archive, parse_pack_toml, to_pack_source,
};
pub(crate) use manager::FactoryPack;
pub use manager::{LoadedPack, PackManager, PackStatus, StageOutcome};
pub use verify::{KeyRing, TrustedKey, VerifiedPack, verify_staged_pack};

#[derive(Debug)]
pub enum PackError {
    Io(std::io::Error),
    Archive,
    Limit,
    Toml,
    Manifest,
    Digest,
    UnknownKey,
    Signature,
    Incompatible,
    Module(String),
    InvalidSlot,
}

impl From<std::io::Error> for PackError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "script pack error: {self:?}")
    }
}

impl std::error::Error for PackError {}
