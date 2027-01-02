//! Service doubles for the actual 26B131 startup translation unit. Darwin
//! adds one leading underscore to each of these Itanium and C symbols.
#![allow(unsafe_code, reason = "test-only Darwin symbol names and native ABI")]

use std::ffi::{c_char, c_void};
use std::ptr;

use crate::{MEDIA, native, record};

macro_rules! notification {
    ($name:ident, $symbol:literal, $event:literal) => {
        // SAFETY: The matching service takes no arguments and returns void.
        #[unsafe(export_name = $symbol)]
        extern "C" fn $name() {
            record($event);
        }
    };
}
macro_rules! registration {
    ($name:ident, $symbol:literal, $event:literal) => {
        // SAFETY: The matching service takes no arguments and returns bool.
        #[unsafe(export_name = $symbol)]
        extern "C" fn $name() -> bool {
            record($event)
        }
    };
}

notification!(boot, "_ZN6pectin7bootdev4initEv", "tree");
notification!(prepare, "_ZN6pectin6header7prepareEv", "console");
notification!(pins, "_ZN6pectin6header5startEv", "pins");
notification!(mac, "_ZN6pectin3eth16prepare_boot_macEv", "mac");
registration!(sync, "_ZN6pectin3eth22register_timesync_stubEv", "sync");
registration!(aes, "_ZN6pectin3aes16register_serviceEv", "aes");
registration!(mailbox, "_ZN6pectin4mbox4initEv", "mailbox");
notification!(board, "_ZN6pectin7sysinfo7publishEv", "board");
notification!(store, "_ZN6pectin7nvstore4initEv", "store");
registration!(sd, "_ZN6pectin5sdhci16register_serviceEv", "sd");
registration!(nvme, "_ZN6pectin4nvme13register_nvmeEv", "nvme");
registration!(gpu, "_ZN6pectin3v3d4initEv", "gpu");
registration!(
    accelerator,
    "_ZN6pectin7v3d_svc16register_serviceEv",
    "accelerator"
);
registration!(display, "_ZN6pectin7display16register_displayEv", "display");
registration!(ethernet, "_ZN6pectin3eth17register_ethernetEv", "ethernet");
notification!(wifi, "_ZN6pectin4wifi5probeEv", "wifi");
registration!(button, "_ZN6pectin6pwrbtn5startEv", "button");
registration!(smc, "_ZN6pectin3smc5startEv", "smc");
notification!(
    release,
    "_ZN6pectin5sdhci20root_device_resolvedEv",
    "release sd"
);
notification!(audio, "_ZN6pectin10hdmi_audio15register_deviceEv", "audio");
registration!(camera, "_ZN6pectin3cam4initEv", "camera");

// SAFETY: The startup path owns the checked slot array throughout the call.
#[unsafe(export_name = "pectin_rp1_initialize")]
extern "C" fn rp1(_: *const [u32; 6]) {
    record("rp1");
}

// SAFETY: Return the same permanent, zeroed 92-byte, four-byte aligned
// BoardKeys record as the original fixture. No key operation is performed.
#[unsafe(export_name = "_ZN6pectin8keystore4initEv")]
extern "C" fn keys() -> *const [u32; 23] {
    static EMPTY: [u32; 23] = [0; 23];
    record("keystore");
    &EMPTY
}

// SAFETY: Firmware supplies a borrowed, five-byte ACT configuration.
#[unsafe(export_name = "_ZN6pectin7bootdev12activity_ledEv")]
extern "C" fn activity_led() -> *const [u8; 5] {
    static CONFIG: [u8; 5] = [0; 5];
    &CONFIG
}

// SAFETY: led_policy.hpp checks this permanent record's size and alignment.
#[unsafe(export_name = "_ZN6pectin3led8hardwareE")]
static mut HARDWARE: [u64; 4] = [0; 4];

#[repr(C)]
struct LedConfig([u8; 5]);

// SAFETY: The ACT driver takes a five-byte config by value and a borrowed
// hardware record. Return Startup::running or Startup::failed.
#[unsafe(export_name = "pectin_led_start")]
extern "C" fn led(_: LedConfig, _: *mut c_void, _: u64, _: u64) -> u8 {
    if record("led") { 2 } else { 0 }
}

// SAFETY: The original probe always reports the mailbox unavailable.
#[unsafe(export_name = "_ZN6pectin4mbox8is_readyEv")]
extern "C" fn ready() -> bool {
    false
}

// SAFETY: The absent charge setting leaves the output unwritten.
#[unsafe(export_name = "_ZN6pectin7bootdev21rtc_charge_microvoltsERj")]
extern "C" fn charge(_: *mut u32) -> bool {
    false
}

// SAFETY: The RTC double borrows neither optional output after return.
#[unsafe(export_name = "pectin_rtc_register")]
extern "C" fn rtc(_: *const c_void, _: *const u32, _: *const [u32; 9]) -> bool {
    record("rtc")
}

// SAFETY: The controller accepts the method count and six scalar indices.
#[unsafe(export_name = "pectin_nvram_register")]
extern "C" fn nvram(_: u32, _: u32, _: u32, _: u32, _: u32, _: u32, _: u32) -> bool {
    record("nvram")
}

// SAFETY: cooling_policy.hpp checks this permanent, zeroed 64-byte
// firmware configuration and its four-byte alignment.
#[unsafe(export_name = "_ZN6pectin7bootdev7coolingEv")]
extern "C" fn cooling() -> *const [u32; 16] {
    static CONFIG: [u32; 16] = [0; 16];
    &CONFIG
}

// SAFETY: No mailbox channel is available to the doubles.
#[unsafe(export_name = "_ZN6pectin4mbox13board_channelEv")]
extern "C" fn channel() -> *const c_void {
    ptr::null()
}

// SAFETY: No AVS mapping is available to the doubles.
#[unsafe(export_name = "_ZN6pectin4mbox11avs_mappingEv")]
extern "C" fn avs() -> *const c_void {
    ptr::null()
}

// SAFETY: Zero indicates an unavailable RP1 window.
#[unsafe(export_name = "pectin_rp1_base")]
extern "C" fn base() -> u64 {
    0
}

// SAFETY: The fan consumes only the service event in the workload.
#[unsafe(export_name = "pectin_fan_init")]
extern "C" fn fan(_: *const c_void, _: *const c_void, _: *const c_void, _: u64) -> bool {
    record("fan")
}

// SAFETY: The native driver lends the revision and address providers to
// Bluetooth. Neither provider touches hardware in this process.
#[unsafe(export_name = "_ZN6pectin4mbox21cached_board_revisionEv")]
extern "C" fn revision() -> u32 {
    0
}

// SAFETY: An unavailable MAC leaves its destination unwritten.
#[unsafe(export_name = "_ZN6pectin3eth15get_mac_addressEPh")]
extern "C" fn address(_: *mut u8) -> bool {
    false
}

// SAFETY: The registration double neither invokes nor retains its callbacks.
#[unsafe(export_name = "pectin_bluetooth_register")]
extern "C" fn bluetooth(
    _: *const c_void,
    _: extern "C" fn() -> u32,
    _: extern "C" fn(*mut u8) -> bool,
    _: *const [u32; 16],
) -> bool {
    record("bt")
}

// SAFETY: The name is checked by address. It remains owned by the caller.
#[unsafe(export_name = "_ZN6pectin7nvstore11verify_rootEyPKc")]
extern "C" fn verify(id: u64, path: *const c_char) {
    assert_eq!(id, MEDIA);
    native::check_name(path);
    record("verify");
}

// SAFETY: Preserve the entire 64-bit resolved ID.
#[unsafe(export_name = "_ZN6pectin7bootdev17publish_boot_uuidEy")]
extern "C" fn uuid(id: u64) {
    assert_eq!(id, MEDIA);
    record("uuid");
}
