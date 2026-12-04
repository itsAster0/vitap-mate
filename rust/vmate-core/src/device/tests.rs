use std::fs;

use super::*;

fn dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("vmate-core-device-{name}-{}", std::process::id()));
    // A leftover from an earlier run, if any.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn device_json_keeps_its_format() {
    let file = r#"{"seed":"c2VlZA","seal_secret":"c2Vj","seal_key":"a2V5","refresh":{"server":"https://vmate.aster0.dev","token":"tok","regno":"22BCE0001"},"push_token":"fcm","clock_offset":-3}"#;
    let stored: StoredDevice = serde_json::from_str(file).unwrap();
    let device = Device::from(stored);
    assert_eq!(
        serde_json::to_string(&StoredDevice::from(&device)).unwrap(),
        file
    );
    // From before the refresh token, the FCM token and the clock offset.
    let old: StoredDevice =
        serde_json::from_str(r#"{"seed":"s","seal_secret":"x","seal_key":"k"}"#).unwrap();
    let old = Device::from(old);
    assert_eq!(
        serde_json::to_string(&StoredDevice::from(&old)).unwrap(),
        r#"{"seed":"s","seal_secret":"x","seal_key":"k","refresh":null,"push_token":null,"clock_offset":0}"#
    );
}

#[test]
fn the_device_is_read_once_and_kept_per_core() {
    let dir = dir("kept");
    let core = Core::for_test(&dir);
    let seed = core.device().seed;
    core.set_clock_offset(42);
    // Every signed call asks for the clock: it comes from memory, not the file.
    fs::write(dir.join(FILE), "not json").unwrap();
    assert_eq!(core.server_now() - core.shared.unix_now(), 42);
    assert_eq!(core.device().seed, seed);
    core.set_clock_offset(7);

    // Another core reads what this one wrote.
    let other = Core::for_test(&dir);
    let device = other.device();
    assert!(device.seed == seed && device.clock_offset == 7);
    let _ = fs::remove_dir_all(&dir);
}
