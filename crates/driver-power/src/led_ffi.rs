//! Native ACT LED interface in native/led_policy.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage for ACT LED discovery, activation and the native worker"
)]

use crate::led::{self, Action, Config, Load, Program};
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use pectin_kernel_io_pages::IoPages;
use pectin_platform_bcm2712::aon::Bank;
use pectin_platform_firmware::Tree;

const _: () = {
    assert!(size_of::<Config>() == 5 && align_of::<Config>() == 1);
    assert!(offset_of!(Config, active_low) == 1 && offset_of!(Config, pin) == 2);
    assert!(offset_of!(Config, trigger) == 3 && offset_of!(Config, start) == 4);
    assert!(size_of::<Program>() == 16 && align_of::<Program>() == 4);
    assert!(offset_of!(Program, mask) == 0 && offset_of!(Program, levels) == 4);
    assert!(offset_of!(Program, action) == 12 && size_of::<Action>() == 1);
    assert!(size_of::<Load>() == 16 && align_of::<Load>() == 8);
    assert!(offset_of!(Load, average) == 0 && offset_of!(Load, scale) == 8);
};

/// # Safety
/// Lend the initialized, immutable firmware copy throughout the call.
// SAFETY: led_policy.hpp supplies the bounded firmware tree. No bytes escape.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_led_discover(tree: Tree<'_>) -> Config {
    led::discover(tree)
}

/// # Safety
/// Run once during serialized discovery with an initialized configuration
/// and exclusive output. Lend the unique startup lock slot and non-throwing
/// XNU allocator. Supply the AON physical address and host page mask. The
/// synchronous mapping callback must not retain the page record. On success
/// the mapped bank, lock and register callbacks must outlive all LED consumers.
// SAFETY: Board startup calls this before publishing the LED or starting SD.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_led_start(
    config: Config,
    bank: &Bank,
    allocate: unsafe extern "C" fn() -> *mut c_void,
    physical: u64,
    page_mask: u64,
    map: unsafe extern "C" fn(&IoPages, usize) -> bool,
    program: &mut Program,
) -> bool {
    // SAFETY: The shared lock slot has a single owner at this point in discovery.
    if !config.valid || !unsafe { bank.initialize(allocate) } {
        return false;
    }
    const BYTES: usize = 0x40;
    let pages = IoPages::covering(physical, BYTES, page_mask);
    // SAFETY: The native callback borrows the planned pages only for mapping.
    if !unsafe { map(&pages, BYTES) } {
        return false;
    }
    // SAFETY: map installed the 64-byte window before any register access.
    let gpio = unsafe { bank.mapped() };
    *program = led::start(
        config,
        gpio.direction(),
        || gpio.data(),
        |mask, bits| gpio.write_data(mask, bits),
    );
    true
}

/// # Safety
/// Invoke on the dedicated IOKit thread with the program returned by start.
/// The mapped bank, lock slot and all non-throwing callbacks must live for
/// the thread's lifetime. No GPIO lock may be held on entry.
// SAFETY: The worker passes a copy of the published program and static callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_led_blink(
    program: Program,
    bank: &Bank,
    load: extern "C" fn() -> Load,
    sleep: extern "C" fn(u32),
) {
    // SAFETY: Startup publishes the mapped bank before creating this worker.
    let gpio = unsafe { bank.mapped() };
    led::blink(
        program,
        || load(),
        |mask, bits| gpio.write_data(mask, bits),
        |ms| sleep(ms),
    );
}
