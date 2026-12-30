//! Entry points for native/fan_policy.hpp. The C++ owner initializes the
//! records and holds the fan lock during updates after startup.
#![allow(unsafe_code, reason = "C linkage and the freestanding panic trap")]

use crate::fan::{
    Board, Config, Controller, Drive, PollSample, PollState, Program, Property, RequestResult,
};
use core::ffi::{c_char, c_void};
use pectin_kernel_io_pages::IoPages;
use pectin_platform_firmware::Tree;

/// # Safety
/// Lend a live firmware view and a separate, exclusively borrowed zeroed Config.
/// Keep the initialized firmware copy immutable throughout the call.
// SAFETY: cooling_policy.hpp passes the bounded firmware copy and a fresh local.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_discover(tree: Tree<'_>, config: &mut Config) {
    crate::cooling::discover(tree, config);
}

/// # Safety
/// Initialize the controller before publication. The immutable configuration
/// and mutable controller must be disjoint. Synchronous, non-unwinding native
/// operations access only platform services, lock storage and mapped registers.
// SAFETY: fan_rp1.cpp starts the worker only after this borrow ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_start(
    control: &mut Controller,
    config: &Config,
    mode: u32,
    open: extern "C" fn(*const c_char, bool) -> Board,
    connect: extern "C" fn(&IoPages, &IoPages, &IoPages, u32, u32) -> bool,
    full: extern "C" fn(),
    probe: extern "C" fn(&IoPages, &IoPages, u32, u32, u32) -> u32,
) -> Program {
    control.start(
        config,
        mode,
        |route, valid| open(route.as_ptr(), valid),
        |gpio, rio, pads, bank, aliases| connect(gpio, rio, pads, bank, aliases),
        || full(),
        |pwm, clock, bytes, range, duty| probe(pwm, clock, bytes, range, duty),
    )
}

/// # Safety
/// Exclusively lend the disjoint controller and program after thread creation
/// fails and the native owner has already restored full cooling.
// SAFETY: No worker or client can access either record on this startup failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_worker_failed(control: &mut Controller, program: &mut Program) {
    control.worker_failed(program);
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
/// Pass a private initialized snapshot and a live platform registry entry.
/// The native KPI functions run synchronously and must never unwind.
// SAFETY: The controller is copied under lock or owned by the startup thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_publish(
    control: &Controller,
    platform: *mut c_void,
    flag: unsafe extern "C" fn(*mut c_void, *const c_char, bool) -> bool,
    text: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> bool,
    number: unsafe extern "C" fn(*mut c_void, *const c_char, u64, u32) -> bool,
) {
    control.publish(|key, property| {
        // SAFETY: All labels have static storage. The platform service
        // remains live and each property keeps its original type and width.
        unsafe {
            match property {
                Property::Flag(value) => flag(platform, key.as_ptr(), value),
                Property::Text(value) => text(platform, key.as_ptr(), value.as_ptr()),
                Property::Number(value, width) => {
                    number(platform, key.as_ptr(), value.into(), width)
                }
            };
        }
    });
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
) -> Drive {
    state.update(control, config, sample)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
