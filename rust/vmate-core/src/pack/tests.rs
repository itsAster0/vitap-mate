use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use vmate_domain::pack_state::{
    MAX_ARCHIVE_BYTES, MAX_ARCHIVE_FILE_BYTES, MAX_ARCHIVE_FILES, PackAdvertisement, PackChannel,
    PackHealth, PackManifest, PackState, RollbackOutcome, SkipReason, SlotHealth, SlotId,
};
use vmate_script::Vm;

use super::verify::{digest, sign_manifest};
use super::*;
use crate::store::fs::{FileSystem, Fs, InMemoryFs};

const STATE: &str = "/data/packs/state.json";
const A: &str = "/data/packs/slot_a/pack.tar.gz";
const B: &str = "/data/packs/slot_b/pack.tar.gz";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn archive(version: u32, extra: &[u8]) -> Vec<u8> {
    let toml = format!(
        r#"id = "vitapmate.core"
version = {version}
api = 0
min_engine = 1
[capabilities]
captcha = false
[entries]
main = "screens/main.luau"
"#
    );
    encode_pack_archive(&BTreeMap::from([
        ("pack.toml".into(), toml.into_bytes()),
        (
            "screens/main.luau".into(),
            format!("return {version}").into_bytes(),
        ),
        ("lib.luau".into(), extra.to_vec()),
    ]))
    .unwrap()
}

fn ad(version: u32, bytes: &[u8]) -> PackAdvertisement {
    let manifest = PackManifest {
        channel: Default::default(),
        schema: 1,
        pack_id: "vitapmate.core".into(),
        version,
        api: 0,
        min_engine: 1,
        max_engine: Some(9),
        content_sha256: None,
        archive_sha256: digest(bytes),
        archive_bytes: bytes.len() as u64,
        key_id: "release".into(),
        published_at: 1,
    };
    let json = serde_json::to_string_pretty(&manifest).unwrap();
    PackAdvertisement {
        channel: manifest.channel,
        version,
        api: 0,
        min_engine: 1,
        content_sha256: None,
        archive_sha256: manifest.archive_sha256,
        archive_bytes: manifest.archive_bytes,
        url: "https://example.org/pack".into(),
        signature_b64: sign_manifest(&json, &key()),
        manifest_json: json,
        rollout_pct: 100,
        pinned_sha256: None,
    }
}

fn open(fs: &Arc<InMemoryFs>, version: u32) -> Result<PackManager, PackError> {
    PackManager::open(
        Fs::new(fs.clone()),
        Path::new("/data"),
        Path::new("/cache"),
        &FactoryPack::load(archive(version, b"return true"), Path::new("/cache"), 0, 4)?,
        KeyRing::from([(
            "release".into(),
            TrustedKey {
                key: key().verifying_key(),
                allowed_channels: vec![PackChannel::Stable],
            },
        )]),
        (0, 4),
        Arc::new(crate::runtime::ManualClock::at(1234)),
    )
}

fn state(fs: &InMemoryFs) -> PackState {
    serde_json::from_slice(&fs.read_raw(STATE).unwrap()).unwrap()
}

fn stage(manager: &PackManager, version: u32, slot: SlotId) -> Vec<u8> {
    // This module must compile without running its top-level side effects.
    let bytes = archive(version, b"error('must not execute')");
    let outcome = manager
        .stage_and_activate(&ad(version, &bytes), &bytes, "id", 42)
        .unwrap();
    assert_eq!(outcome, StageOutcome::Activated { slot });
    assert_eq!(manager.active().slot, slot);
    bytes
}

fn pending_a(fs: &Arc<InMemoryFs>) -> PackManager {
    let manager = open(fs, 1).unwrap();
    stage(&manager, 2, SlotId::B);
    assert!(manager.mark_healthy().unwrap());
    stage(&manager, 3, SlotId::A);
    manager
}

#[test]
fn activation_commits_only_the_inactive_slot_and_preserves_in_flight_sources() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = open(&fs, 1).unwrap();
    assert_eq!(manager.active().slot, SlotId::A);
    assert!(manager.active().is_factory);
    let b = stage(&manager, 2, SlotId::B);
    let old = manager.active();
    assert_eq!(old.meta.installed_at_ms, 42);
    assert_eq!(manager.status().health_label, "Pending (0)");
    assert!(manager.mark_healthy().unwrap());
    assert!(!manager.mark_healthy().unwrap());
    assert_eq!(state(&fs).health, SlotHealth::Confirmed);
    let a = stage(&manager, 3, SlotId::A);
    assert_eq!(fs.read_raw(B).unwrap(), b);
    assert_eq!(fs.read_raw(A).unwrap(), a);
    assert_eq!(old.source.get("screens/main.luau"), Some("return 2"));
    assert_eq!(
        state(&fs).health,
        SlotHealth::Pending {
            boot_attempts: 0,
            fallback: SlotId::B
        }
    );
    let current = manager.active();
    assert_eq!(
        current.bytecode_dir,
        Path::new("/cache/bytecode").join(format!("{}_e4", digest(&a)))
    );
    let index: BTreeMap<String, String> = serde_json::from_slice(
        &fs.read_raw(current.bytecode_dir.join("index.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(index.len(), 2);
    for (module, file) in index {
        let expected = Vm::compile_to_bytecode(current.source.get(&module).unwrap()).unwrap();
        assert_eq!(
            fs.read_raw(current.bytecode_dir.join(file)).unwrap(),
            expected.as_bytes()
        );
    }
}

#[test]
fn boot_attempts_are_durable_before_use_and_third_boot_quarantines() {
    let fs = Arc::new(InMemoryFs::new());
    let failed = pending_a(&fs).active().meta.sha256.clone();
    for n in 1..=2 {
        let manager = open(&fs, 1).unwrap();
        assert_eq!(manager.active().slot, SlotId::A);
        assert_eq!(
            state(&fs).health,
            SlotHealth::Pending {
                boot_attempts: n,
                fallback: SlotId::B
            }
        );
    }
    let manager = open(&fs, 1).unwrap();
    assert_eq!(manager.active().slot, SlotId::B);
    assert_eq!(manager.status().health_label, "Confirmed");
    assert_eq!(state(&fs).quarantined, [failed]);
    let a = fs.read_raw(A).unwrap();
    assert_eq!(
        manager
            .stage_and_activate(&ad(3, &a), &[], "id", 0)
            .unwrap(),
        StageOutcome::Skipped(SkipReason::Quarantined)
    );
}

#[test]
fn safe_mode_suspends_pending_and_fatal_errors_recover_immediately() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = pending_a(&fs);
    assert!(manager.set_safe_mode(true).unwrap().safe_mode);
    assert!(manager.active().is_factory);
    assert!(!manager.mark_healthy().unwrap());
    drop(manager);
    let manager = open(&fs, 1).unwrap();
    assert!(manager.active().is_factory);
    assert!(!manager.set_safe_mode(false).unwrap().safe_mode);
    assert_eq!(manager.active().slot, SlotId::A);
    let failed_sha256 = manager.active().meta.sha256.clone();
    assert_eq!(
        manager.report_fatal_error().unwrap(),
        RollbackOutcome::RolledBack {
            failed_sha256,
            to: SlotId::B
        }
    );
    assert_eq!(manager.active().slot, SlotId::B);
    assert_eq!(
        manager.report_fatal_error().unwrap(),
        RollbackOutcome::EnteredSafeMode
    );
    assert!(manager.active().is_factory);
    assert!(state(&fs).safe_mode);
    assert_eq!(manager.report_fatal_error().unwrap(), RollbackOutcome::Stop);
}

#[test]
fn apk_upgrade_keeps_quarantine_but_supersedes_ota() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = pending_a(&fs);
    let failed = manager.active().meta.sha256.clone();
    manager.report_fatal_error().unwrap();
    drop(manager);
    let upgraded = open(&fs, 4).unwrap();
    assert!(upgraded.active().is_factory);
    assert!(matches!(upgraded.active().slot, SlotId::A | SlotId::B));
    assert_eq!(upgraded.status().version, 4);
    assert_eq!(state(&fs).quarantined, [failed]);
}

#[test]
fn missing_tampered_and_corrupt_slots_fall_back_safely() {
    for path in [
        A,
        "/data/packs/slot_a/manifest.json",
        "/data/packs/slot_a/signature.b64",
    ] {
        let fs = Arc::new(InMemoryFs::new());
        drop(pending_a(&fs));
        fs.corrupt_file(path, b"invalid");
        assert_eq!(open(&fs, 1).unwrap().active().slot, SlotId::B);
        assert_eq!(state(&fs).quarantined.len(), 1);
        fs.remove_file(Path::new(B)).unwrap();
        let manager = open(&fs, 1).unwrap();
        assert!(manager.active().is_factory);
        assert!(manager.status().safe_mode);
    }
}

#[test]
fn failed_writes_preserve_activation_and_boot_sweeps_orphans() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = open(&fs, 1).unwrap();
    let b = stage(&manager, 2, SlotId::B);
    manager.mark_healthy().unwrap();
    let before = fs.read_raw(STATE);
    let a = archive(3, b"return true");
    for full in [true, false] {
        fs.fail_writes_enospc(full);
        if full {
            assert!(!manager.mark_healthy().unwrap());
            assert!(open(&fs, 1).is_err());
        } else {
            fs.crash_next_write();
        }
        assert!(matches!(
            manager.stage_and_activate(&ad(3, &a), &a, "id", 1),
            Err(PackError::Io(_))
        ));
        assert_eq!(fs.read_raw(STATE), before);
        assert_eq!(manager.active().slot, SlotId::B);
        assert_eq!(fs.read_raw(B).unwrap(), b);
    }
    assert_eq!(fs.temp_files_in("/data/packs").len(), 1);
    drop(manager);
    assert_eq!(open(&fs, 1).unwrap().active().slot, SlotId::B);
    assert!(fs.temp_files_in("/data/packs").is_empty());
}

#[test]
fn cache_failure_is_disposable() {
    let fs = Arc::new(InMemoryFs::new());
    fs.write_raw("/cache/bytecode", b"blocks mkdir");
    let manager = open(&fs, 1).unwrap();
    stage(&manager, 2, SlotId::B);
    drop(manager);
    assert_eq!(open(&fs, 1).unwrap().active().slot, SlotId::B);
}

fn gzip(tar: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(tar).unwrap();
    encoder.finish().unwrap()
}

fn tar(bytes: &[u8]) -> Vec<u8> {
    let mut tar = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut tar).unwrap();
    tar
}

fn fix_checksum(header: &mut [u8]) {
    header[148..156].fill(b' ');
    let sum: usize = header[..512].iter().map(|&b| usize::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
}

#[test]
fn rejected_updates_never_touch_slots_or_state() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = open(&fs, 1).unwrap();
    let b = stage(&manager, 2, SlotId::B);
    manager.mark_healthy().unwrap();
    let before = fs.read_raw(STATE);
    let before_a = fs.read_raw(A).unwrap();
    let bytes = archive(3, b"return 1");
    let reject = |ad: PackAdvertisement, archive: &[u8]| {
        let error = manager
            .stage_and_activate(&ad, archive, "id", 42)
            .unwrap_err();
        assert_eq!(manager.active().slot, SlotId::B);
        assert_eq!(fs.read_raw(STATE), before);
        assert_eq!(fs.read_raw(B).unwrap(), b);
        assert_eq!(fs.read_raw(A).unwrap(), before_a);
        error
    };
    let mut altered = ad(3, &bytes);
    altered.manifest_json.push(' ');
    assert!(matches!(reject(altered, &bytes), PackError::Signature));
    let mut wrong = ad(3, &bytes);
    wrong.signature_b64 = sign_manifest(&wrong.manifest_json, &SigningKey::from_bytes(&[8; 32]));
    assert!(matches!(reject(wrong, &bytes), PackError::Signature));
    let mut dishonest = ad(3, &bytes);
    dishonest.version = 99;
    assert!(matches!(reject(dishonest, &bytes), PackError::Manifest));
    assert!(matches!(reject(ad(4, &bytes), &bytes), PackError::Manifest));
    let mut tampered = bytes.clone();
    tampered[0] ^= 1;
    assert!(matches!(
        reject(ad(3, &bytes), &tampered),
        PackError::Digest
    ));
    for invalid in [b"return (".as_slice(), b"\x1bLua", b"\xff"] {
        let broken = archive(3, invalid);
        assert!(matches!(
            reject(ad(3, &broken), &broken),
            PackError::Module(_)
        ));
    }
    let bomb = gzip(&vec![0; MAX_ARCHIVE_BYTES as usize + 1]);
    assert!(matches!(reject(ad(3, &bomb), &bomb), PackError::Limit));
    let mut traversal = tar(&bytes);
    traversal[..100].fill(0);
    traversal[..12].copy_from_slice(b"../evil.luau");
    fix_checksum(&mut traversal);
    let bad = gzip(&traversal);
    assert!(matches!(reject(ad(3, &bad), &bad), PackError::Archive));
}

#[test]
fn strict_ustar_rejects_links_devices_extensions_duplicates_and_trailing_data() {
    let bytes = archive(3, b"return true");
    let original = tar(&bytes);
    for flag in b"1234567xgL" {
        let mut bad = original.clone();
        bad[156] = *flag;
        fix_checksum(&mut bad);
        assert!(decode_pack_archive(&gzip(&bad)).is_err());
    }
    let mut duplicate = original[..1024].to_vec();
    duplicate.extend(&original);
    assert!(decode_pack_archive(&gzip(&duplicate)).is_err());
    assert!(decode_pack_archive(&gzip(&original[..original.len() - 512])).is_err());
    assert!(decode_pack_archive(&[bytes.as_slice(), &bytes].concat()).is_err());
    let mut bad = original;
    bad[1] ^= 1;
    assert!(decode_pack_archive(&gzip(&bad)).is_err());
}

#[test]
fn deterministic_ustar_and_limits() {
    let files = BTreeMap::from([
        ("a".to_string(), vec![]),
        (
            format!("{}/module.luau", "x".repeat(155)),
            vec![1; MAX_ARCHIVE_FILE_BYTES],
        ),
    ]);
    let bytes = encode_pack_archive(&files).unwrap();
    assert_eq!(encode_pack_archive(&files).unwrap(), bytes);
    assert_eq!(decode_pack_archive(&bytes).unwrap(), files);
    for name in [
        "../evil.luau",
        "a/../b",
        "/abs",
        "a\\b",
        "a\0b",
        "a//b",
        "./b",
        "C:/bad",
    ] {
        assert!(encode_pack_archive(&BTreeMap::from([(name.into(), vec![])])).is_err());
    }
    let too_many = (0..=MAX_ARCHIVE_FILES)
        .map(|i| (i.to_string(), vec![]))
        .collect();
    assert!(encode_pack_archive(&too_many).is_err());
    assert!(
        encode_pack_archive(&BTreeMap::from([(
            "x".into(),
            vec![0; MAX_ARCHIVE_FILE_BYTES + 1]
        )]))
        .is_err()
    );
    assert!(decode_pack_archive(&vec![0; MAX_ARCHIVE_BYTES as usize + 1]).is_err());
}

#[test]
fn metadata_parser_handles_repository_format_and_rejects_ambiguous_metadata() {
    let raw = include_str!("../../../../scripts/pack.toml");
    assert_eq!(parse_pack_toml(raw).unwrap().id, "vitapmate.core");
    for bad in [
        format!("id = \"other\"\n{raw}"),
        format!("unknown = 3\n{raw}"),
        format!("{raw}\n[entries]"),
        format!("{raw}\nmain = \"../evil.luau\""),
        raw.replace("version = 1", "version = 01"),
    ] {
        assert!(parse_pack_toml(&bad).is_err());
    }
}

#[test]
fn verification_checks_key_engine_range_and_signed_size() {
    let bytes = archive(2, b"return true");
    let ad = ad(2, &bytes);
    let keys = KeyRing::from([(
        "release".into(),
        TrustedKey {
            key: key().verifying_key(),
            allowed_channels: vec![PackChannel::Stable],
        },
    )]);
    let check = |keys: &KeyRing, api, version| {
        verify_staged_pack(
            &ad.manifest_json,
            &ad.signature_b64,
            &bytes,
            keys,
            api,
            version,
        )
    };
    assert!(matches!(
        check(&KeyRing::new(), 0, 4),
        Err(PackError::UnknownKey)
    ));
    for (api, version) in [(1, 4), (0, 0), (0, 10)] {
        assert!(matches!(
            check(&keys, api, version),
            Err(PackError::Incompatible)
        ));
    }
    for version in [1, 9] {
        assert!(check(&keys, 0, version).is_ok());
    }
    let mut manifest: PackManifest = serde_json::from_str(&ad.manifest_json).unwrap();
    manifest.archive_bytes += 1;
    let json = serde_json::to_string(&manifest).unwrap();
    assert!(matches!(
        verify_staged_pack(&json, &sign_manifest(&json, &key()), &bytes, &keys, 0, 4),
        Err(PackError::Digest)
    ));
}

#[test]
fn partial_staging_cannot_commit_and_a_bad_fallback_enters_safe_mode() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = open(&fs, 1).unwrap();
    stage(&manager, 2, SlotId::B);
    manager.mark_healthy().unwrap();
    let before = fs.read_raw(STATE);
    // Force the third write to fail after both manifest files are already committed.
    fs.remove_file(Path::new(A)).unwrap();
    fs.create_dir_all(Path::new(A)).unwrap();
    let a = archive(3, b"return true");
    assert!(manager.stage_and_activate(&ad(3, &a), &a, "id", 1).is_err());
    assert!(fs.read_raw("/data/packs/slot_a/signature.b64").is_some());
    assert_eq!(before, fs.read_raw(STATE));
    assert_eq!(manager.active().slot, SlotId::B);
    fs.remove_dir_all(Path::new(A)).unwrap();
    stage(&manager, 3, SlotId::A);
    fs.truncate_file(B, 1);
    assert_eq!(
        manager.report_fatal_error().unwrap(),
        RollbackOutcome::EnteredSafeMode
    );
    assert!(manager.active().is_factory);
    assert!(state(&fs).safe_mode);
}

#[test]
fn pending_blocks_slot_reuse_until_confirmed_or_rolled_back() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = pending_a(&fs);
    let confirmed = fs.read_raw(B).unwrap();
    let before = fs.read_raw(STATE);
    let c = archive(4, b"return true");
    assert_eq!(
        manager
            .stage_and_activate(&ad(4, &c), &c, "id", 42)
            .unwrap(),
        StageOutcome::Skipped(SkipReason::Pending)
    );
    assert_eq!(fs.read_raw(B).unwrap(), confirmed);
    assert_eq!(fs.read_raw(STATE), before);
    manager.report_fatal_error().unwrap();
    assert_eq!(manager.health(), PackHealth::RolledBack);
    assert_eq!(manager.last_rollback().unwrap().at, 1);
    assert_eq!(manager.active().slot, SlotId::B);
    assert_eq!(manager.active().meta.sha256, digest(&confirmed));
    assert_eq!(
        manager.pack_status().content_sha256,
        digest(&tar(&confirmed))
    );
    assert_eq!(open(&fs, 1).unwrap().active().slot, SlotId::B);
    stage(&manager, 4, SlotId::A);
}

#[test]
fn channel_must_match_signed_manifest_and_compiled_key_scope() {
    let bytes = archive(2, b"return true");
    let mut advertised = ad(2, &bytes);
    let keys = KeyRing::from([(
        "release".into(),
        TrustedKey {
            key: key().verifying_key(),
            allowed_channels: vec![PackChannel::Dev],
        },
    )]);
    assert!(matches!(
        verify_staged_pack(
            &advertised.manifest_json,
            &advertised.signature_b64,
            &bytes,
            &keys,
            0,
            4
        ),
        Err(PackError::UnknownKey)
    ));
    let manager = open(&Arc::new(InMemoryFs::new()), 1).unwrap();
    advertised.channel = PackChannel::Preview;
    assert!(matches!(
        manager.stage_and_activate(&advertised, &bytes, "id", 0),
        Err(PackError::Manifest)
    ));
}

#[test]
fn staging_rechecks_the_generation_and_rejects_a_forged_content_hash() {
    let manager = open(&Arc::new(InMemoryFs::new()), 1).unwrap();
    let bytes = archive(2, b"return true");
    let mut ad = ad(2, &bytes);
    ad.content_sha256 = Some("0".repeat(64));
    assert!(matches!(
        manager.stage_and_activate(&ad, &bytes, "id", 1),
        Err(PackError::Digest)
    ));
    ad.content_sha256 = Some(digest(&tar(&bytes)));
    let staged = manager.stage(&ad, &bytes, "id").unwrap().unwrap();
    manager.set_safe_mode(true).unwrap();
    assert_eq!(
        manager.activate(&staged, 1).unwrap(),
        StageOutcome::Skipped(SkipReason::Superseded)
    );
    assert_eq!(manager.pack_status().health, PackHealth::SafeMode);
}

#[test]
fn apk_upgrade_with_same_version_new_factory_hash_reseeds_slot_a_without_safe_mode() {
    let mem = Arc::new(InMemoryFs::new());
    let first = archive(1, b"return 1");
    let first_sha = digest(&first);
    let m1 = PackManager::open(
        Fs::new(mem.clone()),
        Path::new("/data"),
        Path::new("/cache"),
        &FactoryPack::load(first, Path::new("/cache"), 0, 4).unwrap(),
        KeyRing::default(),
        (0, 4),
        Arc::new(crate::runtime::ManualClock::at(1234)),
    )
    .unwrap();
    assert_eq!(m1.active().slot, SlotId::A);
    assert_eq!(m1.active().meta.sha256, first_sha);
    assert!(!m1.status().safe_mode);
    drop(m1);

    // Upgrade to a new APK whose factory pack is still version 1 but has a new digest.
    let second = archive(1, b"return 2");
    let second_sha = digest(&second);
    assert_ne!(first_sha, second_sha);
    let m2 = PackManager::open(
        Fs::new(mem),
        Path::new("/data"),
        Path::new("/cache"),
        &FactoryPack::load(second, Path::new("/cache"), 0, 4).unwrap(),
        KeyRing::default(),
        (0, 4),
        Arc::new(crate::runtime::ManualClock::at(1234)),
    )
    .unwrap();
    assert!(!m2.status().safe_mode);
    assert_eq!(m2.pack_status().health, PackHealth::Confirmed);
    assert_eq!(m2.active().slot, SlotId::A);
    assert!(m2.active().is_factory);
    assert_eq!(m2.active().meta.sha256, second_sha);
    assert!(m2.snapshot().slot_b.is_none());
    assert!(m2.last_rollback().is_none());
}

#[test]
fn manual_slot_switch_verifies_and_activates_inactive_slot() {
    let fs = Arc::new(InMemoryFs::new());
    let manager = open(&fs, 1).unwrap();
    // Slot B is empty, so switching to it fails cleanly.
    assert!(matches!(
        manager.switch_slot(SlotId::B),
        Err(PackError::InvalidSlot)
    ));
    // Install v2 into Slot B while factory v1 remains in Slot A.
    let v2 = archive(2, b"return 2");
    assert_eq!(
        manager
            .stage_and_activate(&ad(2, &v2), &v2, "id", 42)
            .unwrap(),
        StageOutcome::Activated { slot: SlotId::B }
    );
    assert_eq!(manager.active().slot, SlotId::B);
    assert_eq!(manager.active().meta.version, 2);

    // Manually switch back to Slot A (factory v1).
    let view = manager.switch_slot(SlotId::A).unwrap();
    assert_eq!(view.active_slot, "A");
    assert_eq!(view.version, 1);
    assert!(!view.safe_mode);
    assert_eq!(manager.active().slot, SlotId::A);
    assert!(manager.active().is_factory);

    // Manually switch forward to Slot B (verified v2) again.
    let view = manager.switch_slot(SlotId::B).unwrap();
    assert_eq!(view.active_slot, "B");
    assert_eq!(view.version, 2);
    assert_eq!(manager.active().slot, SlotId::B);
    assert!(!manager.active().is_factory);

    // Switching to the already-active slot is rejected.
    assert!(matches!(
        manager.switch_slot(SlotId::B),
        Err(PackError::InvalidSlot)
    ));
}
