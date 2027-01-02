//! C linkage for native/startup_policy.hpp and native/vmm_identity.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, synchronous Darwin KPIs and the kernel panic trap"
)]

use core::ffi::{c_char, c_void};
use core::mem::{align_of, offset_of, size_of, size_of_val};

use crate::startup::{self, RootActions};
use crate::vmm_identity::Identity;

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

static IDENTITY: Identity = Identity::new();

// SAFETY: Registration publishes one flag. No pointers cross this boundary.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_runtime_enable_bluetooth() {
    IDENTITY.enable_bluetooth();
}

/// # Safety
/// Pass the current sysctl handler's OID and request to Darwin's matching
/// functions from darwin_abi.hpp. Each callback must complete synchronously
/// without retaining its borrowed pointers or writing past the supplied size.
// SAFETY: The native sysctl entry point supplies the actual three functions
// and forwards both opaque request arguments unchanged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_runtime_vmm_present(
    oid: *mut c_void,
    request: *mut c_void,
    self_name: unsafe extern "C" fn(*mut c_char, i32),
    get_default: unsafe extern "C" fn(*const c_char, *mut c_void, u32) -> bool,
    handle_int: unsafe extern "C" fn(*mut c_void, *mut c_void, i32, *mut c_void) -> i32,
) -> i32 {
    IDENTITY.present(
        |name| {
            // SAFETY: proc_selfname receives the exclusive 32-byte stack buffer.
            unsafe { self_name(name.as_mut_ptr().cast(), name.len() as i32) }
        },
        |property, value| {
            // SAFETY: The C string is terminated. PE_get_default can fill one word.
            unsafe {
                get_default(
                    property.as_ptr(),
                    core::ptr::from_mut(value).cast(),
                    size_of_val(value) as u32,
                )
            };
        },
        |present| {
            // SAFETY: sysctl_handle_int borrows the integer only for this request.
            unsafe { handle_int(oid, core::ptr::from_mut(present).cast(), 0, request) }
        },
    )
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
