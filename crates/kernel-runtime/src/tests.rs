//! Portable decisions from tests/drivers/{startup,identity}_host_test.cpp.
#![forbid(unsafe_code)]

use crate::startup::{board_enabled, root_actions, scanout_flip, scanout_target, take_discovery};
use crate::vmm_identity::{Identity, native};

#[test]
fn discovery_and_root_retries() {
    // Both the normal and unavailable workloads supply the same boot argument.
    for (present, enabled, discover) in [
        (true, 1, true),
        (false, 1, false),
        (true, 0, false),
        (true, 2, false),
    ] {
        let pending = core::sync::atomic::AtomicBool::new(true);
        assert!(take_discovery(&pending));
        assert_eq!(board_enabled(present, enabled), discover);

        // A failed lookup can still supply a name for store verification.
        let failed = root_actions(true, 32, 17);
        assert!(failed.report_media && !failed.publish_uuid && !failed.start_services);

        assert!(!take_discovery(&pending));
        let selected = root_actions(true, 32, 0);
        assert!(selected.report_media && selected.publish_uuid && selected.start_services);

        assert!(!take_discovery(&pending));
        let unnamed = root_actions(false, 32, 0);
        assert!(!unnamed.report_media && !unnamed.publish_uuid && unnamed.start_services);

        assert!(!take_discovery(&pending));
        let empty = root_actions(true, 0, -1);
        assert!(!empty.report_media && !empty.publish_uuid && !empty.start_services);
    }
}

#[test]
fn addon_scanout_results() {
    // Darwin status codes supplied by the native add-on host.
    const SUCCESS: i32 = 0;
    const NOT_READY: i32 = 0xe000_02d8_u32 as i32;
    const BUSY: i32 = 0xe000_02d5_u32 as i32;
    const ERROR: i32 = 0xe000_02bc_u32 as i32;
    let target = |result| scanout_target(result, SUCCESS, NOT_READY, BUSY, ERROR);
    assert_eq!(target(0), SUCCESS);
    assert_eq!(target(1), NOT_READY);
    assert_eq!(target(3), BUSY);
    assert_eq!(target(2), ERROR);
    assert!(scanout_flip(0));
    assert!(!scanout_flip(3));
}

#[test]
fn process_identity() {
    let identity = Identity::new();
    let present = |name: &str, default: u32| {
        identity.present(
            |process| process[..name.len()].copy_from_slice(name.as_bytes()),
            |property, value| {
                assert_eq!(property, c"vmm-present");
                assert_eq!(core::mem::size_of_val(value), 4);
                *value = default;
            },
            |value| *value,
        )
    };
    let matches = |name: &str, bluetooth| {
        let mut process = [0; 32];
        process[..name.len()].copy_from_slice(name.as_bytes());
        native(&process, bluetooth)
    };
    assert!(matches("WindowServer", false));
    assert!(matches("corebrightnessd", false));
    assert!(!matches("bluetoothd", false));
    assert_eq!(present("WindowServer", 1), 0);
    assert_eq!(present("corebrightnessd", 1), 0);
    assert_eq!(present("bluetoothd", 1), 1);
    for name in [
        "",
        "W",
        "WindowServe",
        "WindowServer2",
        "windowserver",
        "Finder",
    ] {
        assert!(!matches(name, false), "{name}");
        assert_eq!(present(name, 1), 1, "{name}");
    }
    identity.enable_bluetooth();
    assert!(matches("bluetoothd", true));
    assert!(matches("WindowServer", true));
    assert!(!matches("bluetoothuserd", true));
    assert!(!matches("Finder", true));
    assert_eq!(present("bluetoothd", 1), 0);
    assert_eq!(present("WindowServer", 1), 0);
    assert_eq!(present("bluetoothuserd", 1), 1);
    assert_eq!(present("Finder", 0), 0);
}
