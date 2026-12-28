//! C linkage for native/startup_policy.hpp and native/vmm_identity.hpp.
#![allow(unsafe_code, reason = "C linkage and the kernel panic trap")]

use core::mem::{align_of, offset_of, size_of};

use crate::startup::{self, RootActions};

const _: () = {
    assert!(size_of::<RootActions>() == 3 && align_of::<RootActions>() == 1);
    assert!(offset_of!(RootActions, report_media) == 0);
    assert!(offset_of!(RootActions, publish_uuid) == 1);
    assert!(offset_of!(RootActions, start_services) == 2);
};

/// # Safety
/// Provide exclusive access to the initialized serial startup flag for this call.
// SAFETY: begin_discovery lends its flag only until this returns, before any callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_startup_take_discovery(pending: &mut bool) -> bool {
    startup::take_discovery(pending)
}

// SAFETY: Both boot argument results are initialized scalars passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_startup_board_enabled(present: bool, enabled: i32) -> bool {
    startup::board_enabled(present, enabled)
}

// SAFETY: Only scalar inputs and the checked by-value action layout cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_startup_root_actions(
    has_name: bool,
    capacity: u32,
    status: i32,
) -> RootActions {
    startup::root_actions(has_name, capacity, status)
}

// SAFETY: The native adapter supplies the scanout code and Darwin statuses by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_startup_scanout_target(
    result: u32,
    success: i32,
    not_ready: i32,
    busy: i32,
    error: i32,
) -> i32 {
    startup::scanout_target(result, success, not_ready, busy, error)
}

// SAFETY: The caller passes only the display driver's integer result.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_startup_scanout_flip(result: u32) -> bool {
    startup::scanout_flip(result)
}

/// # Safety
/// Lend the initialized 32-byte process name buffer immutably for this call.
// SAFETY: The native sysctl handler zeroes the full stack buffer before proc_selfname.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_runtime_native_process(
    process: &[u8; 32],
    bluetooth: bool,
) -> bool {
    crate::vmm_identity::native(process, bluetooth)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
