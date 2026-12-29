//! Entry points for native/fan_policy.hpp. The C++ owner initializes the
//! records and holds the fan lock during updates after startup.
#![allow(unsafe_code, reason = "C linkage and the freestanding panic trap")]

use crate::fan::{
    self, Condition, Config, Controller, PollSample, PollState, Range, RequestResult,
};
use pectin_platform_firmware::Tree;

/// # Safety
/// Lend a live firmware view and a separate, exclusively borrowed zeroed Config.
/// All property bytes must remain valid until discovery has returned.
// SAFETY: cooling_policy.hpp passes the synchronous firmware callback and a fresh local.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_discover(tree: Tree<'_>, config: &mut Config) {
    crate::cooling::discover(tree, config);
}

// SAFETY: Unique driver symbol with the two uint32_t inputs declared in fan_policy.hpp.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_fan_pwm_ticks(period_ns: u32, level: u32) -> u32 {
    fan::pwm_ticks(period_ns, level)
}

/// # Safety
/// The range must remain initialized and immutable throughout the call.
// SAFETY: Range::ready borrows the driver's snapshot without retaining it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_range_ready(range: &Range) -> bool {
    range.ready()
}

/// # Safety
/// The controller must be initialized and exclusively lent for this call.
// SAFETY: Controller::request passes the client as an opaque uintptr_t.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_request(
    control: &mut Controller,
    client: usize,
    mode: bool,
    value: u32,
    privileged: bool,
) -> RequestResult {
    control.request(client, mode, value, privileged)
}

/// # Safety
/// The controller must be initialized and exclusively lent for this call.
// SAFETY: Controller::release passes only an identity and the mutable record.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_release(control: &mut Controller, client: usize) {
    control.release(client);
}

/// # Safety
/// Exclusively lend an initialized controller and supply a valid Condition.
// SAFETY: The C++ enum and its discriminants are checked in fan_policy.hpp.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_emergency(control: &mut Controller, reason: Condition) {
    control.emergency(reason);
}

/// # Safety
/// Exclusively lend the initialized poll state and controller, separate from
/// the immutable configuration. Supply a fully initialized sample.
// SAFETY: fan_rp1.cpp holds the fan lock across the call and any PWM write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_poll(
    state: &mut PollState,
    control: &mut Controller,
    config: &Config,
    sample: PollSample,
) -> bool {
    state.update(control, config, sample)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
