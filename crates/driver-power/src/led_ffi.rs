//! Native ACT LED interface in native/led_policy.hpp.
#![allow(unsafe_code, reason = "C linkage for ACT LED discovery and timing")]

use crate::led::{self, Config, Heartbeat, Start};
use core::mem::{align_of, offset_of, size_of};
use pectin_platform_firmware::Tree;

const _: () = {
    assert!(size_of::<Config>() == 5 && align_of::<Config>() == 1);
    assert!(offset_of!(Config, active_low) == 1 && offset_of!(Config, pin) == 2);
    assert!(offset_of!(Config, trigger) == 3 && offset_of!(Config, start) == 4);
    assert!(size_of::<Heartbeat>() == 12 && align_of::<Heartbeat>() == 4);
    assert!(offset_of!(Heartbeat, short_pause) == 4 && offset_of!(Heartbeat, long_pause) == 8);
};

/// # Safety
/// Lend an initialized firmware view whose callback and immutable property
/// bytes remain valid through this synchronous call.
// SAFETY: led_policy.hpp supplies the bounded firmware tree. No bytes escape.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_led_discover(tree: Tree<'_>) -> Config {
    led::discover(tree)
}

// SAFETY: The driver passes the Start returned by discovery and two sampled flags.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_led_initial(start: Start, active_low: bool, high: bool) -> bool {
    led::initial(start, active_low, high)
}

// SAFETY: The driver copies the sysctl fields and receives the checked schedule by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_led_heartbeat(load: u32, scale: i64) -> Heartbeat {
    led::heartbeat(load, scale)
}
