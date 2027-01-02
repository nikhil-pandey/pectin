//! Apple silicon startup workload from tests/drivers/startup_host_test.cpp at 90a38f77.
//! Each process gets one discovery opportunity and four calls to the actual
//! kernel/runtime/root_search.cpp entry, including successful and failed retries.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, Ordering};

// Link the production startup policy into the same archive as this workload.
mod ffi;
mod startup;
mod vmm_identity;

#[path = "startup_host/addon.rs"]
mod addon;
#[path = "startup_host/native.rs"]
mod native;
#[path = "startup_host/services.rs"]
mod services;

const MEDIA: u64 = 0x1_0000_0005;
static SCENARIO: OnceLock<String> = OnceLock::new();
static RESULT: AtomicI32 = AtomicI32::new(0);

thread_local! {
    static EVENTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn scenario() -> &'static str {
    SCENARIO.get().expect("startup scenario")
}

fn record(event: &'static str) -> bool {
    EVENTS.with_borrow_mut(|events| events.push(event));
    scenario() != "unavailable"
}

fn expect(trace: &[&str]) {
    EVENTS.with_borrow_mut(|events| {
        assert_eq!(events.as_slice(), trace);
        events.clear();
    });
}

fn run(argument: &str) {
    SCENARIO.set(argument.to_owned()).unwrap();
    RESULT.store(17, Ordering::Relaxed);
    assert_eq!(native::search(true, 32), 17);
    let enabled = matches!(scenario(), "normal" | "unavailable");
    let mut once = vec!["check"];
    if enabled {
        once.extend([
            "host", "tree", "console", "rp1", "mac", "sync", "keystore", "aes", "mailbox", "board",
            "store", "led", "rtc", "nvram", "sd", "nvme",
        ]);
        if cfg!(feature = "filled_slot") {
            once.push("add-on");
        }
        once.push("gpu");
        if scenario() == "normal" {
            once.push("accelerator");
        }
        once.extend(["display", "pins", "ethernet", "fan", "wifi", "bt"]);
    }
    native::check_sites(enabled);
    once.extend(["lookup", "media", "verify", "release sd"]);
    expect(&once);

    RESULT.store(0, Ordering::Relaxed);
    assert_eq!(native::search(true, 32), 0);
    expect(&[
        "lookup",
        "media",
        "verify",
        "uuid",
        "button",
        "smc",
        "release sd",
        "audio",
        "camera",
    ]);
    assert_eq!(native::search(false, 32), 0);
    expect(&["lookup", "button", "smc", "release sd", "audio", "camera"]);

    RESULT.store(-1, Ordering::Relaxed);
    assert_eq!(native::search(true, 0), -1);
    expect(&["lookup", "release sd"]);
    println!("PASS platform startup and root retries ({argument})");
}
