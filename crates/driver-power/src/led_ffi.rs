//! Native ACT LED interface in native/led_policy.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage for ACT LED discovery, activation and the native worker"
)]

use crate::led::{self, Action, Config, Load, Program};
use core::mem::{align_of, offset_of, size_of};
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

type Write = extern "C" fn(u32, u32);

/// # Safety
/// Pass a valid configuration from discovery and the mapped bank direction.
/// Callbacks must run synchronously without unwinding. The write callback
/// serializes each masked update under the shared always-on GPIO lock.
// SAFETY: Startup owns the mapped bank until activation is complete.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_led_start(
    config: Config,
    direction: u32,
    read_data: extern "C" fn() -> u32,
    write: Write,
) -> Program {
    led::start(
        config,
        direction,
        || read_data(),
        |mask, bits| write(mask, bits),
    )
}

/// # Safety
/// Invoke on the dedicated IOKit thread with the program returned by start.
/// The mapped bank and all non-throwing callbacks must live for the thread's
/// lifetime. Only the write callback holds the GPIO lock, never across sleep.
// SAFETY: The worker passes a copy of the published program and static callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_led_blink(
    program: Program,
    load: extern "C" fn() -> Load,
    write: Write,
    sleep: extern "C" fn(u32),
) {
    led::blink(
        program,
        || load(),
        |mask, bits| write(mask, bits),
        |ms| sleep(ms),
    );
}
