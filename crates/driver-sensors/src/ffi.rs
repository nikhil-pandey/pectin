//! Entry points for native/fan_policy.hpp. The C++ owner initializes the
//! records and holds the fan lock during updates after startup.
#![allow(unsafe_code, reason = "C linkage and the freestanding panic trap")]

#[cfg(not(target_os = "none"))]
use crate::fan::Trips;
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
/// The caller must exclusively lend initialized Trips and separately lend
/// an immutable, initialized Config for this call.
#[cfg(not(target_os = "none"))]
// SAFETY: Trips::update passes its own state and the firmware configuration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_trips_update(
    trips: &mut Trips,
    config: &Config,
    temp: u32,
) -> u32 {
    trips.update(config, temp)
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
/// Exclusively lend an initialized controller and a disjoint, immutable
/// firmware configuration with valid bool fields for the duration of the call.
#[cfg(not(target_os = "none"))]
// SAFETY: Controller::sample supplies both records and the shared clock decision.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_sample(
    control: &mut Controller,
    config: &Config,
    temp: u32,
    rpm: u32,
    throttled: bool,
) {
    control.sample(config, temp, rpm, throttled);
}

/// # Safety
/// The filtered value must be initialized and exclusively lent for this call.
#[cfg(not(target_os = "none"))]
// SAFETY: TempFilter::update passes its uint32_t accumulator by address.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_filter(filtered: &mut u32, raw: u32, critical: u32) -> u32 {
    fan::filter(filtered, raw, critical)
}

#[cfg(not(target_os = "none"))]
// SAFETY: SlewLimiter::step uses scalar uint32_t and bool arguments only.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_fan_slew(current: u32, target: u32, snap: bool) -> u32 {
    fan::slew(current, target, snap)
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
