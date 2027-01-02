//! Startup calls and the kernel sysctl handler for macOS 26B131.
#![allow(
    unsafe_code,
    reason = "C linkage, synchronous Darwin KPIs and the kernel panic trap"
)]

#[cfg(target_os = "none")]
use core::ffi::{c_char, c_void};
use core::mem::{align_of, offset_of, size_of};

use crate::startup::{self, RootActions};
use crate::vmm_identity::Identity;

/// # Safety
/// Supply a fresh, aligned 16,384-word XNU allocation exclusively.
// SAFETY: root_search.cpp checks KEPT_SITES against the EL1 assembly
// contract and publishes only on the first successful board discovery.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_startup_zero_sites(sites: *mut u64) {
    // SAFETY: The startup thread owns every word through the last
    // volatile store. Native code publishes the table after return.
    unsafe {
        for index in 0..16384 {
            sites.add(index).write_volatile(0);
        }
    }
}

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

#[cfg(target_os = "none")]
// SAFETY: These names and signatures match darwin_abi.hpp at ab472389.
unsafe extern "C" {
    fn kpi_proc_selfname(name: *mut c_char, capacity: i32);
    fn kpi_PE_get_default(key: *const c_char, value: *mut c_void, size: u32) -> bool;
    fn kpi_sysctl_handle_int(
        oid: *mut c_void,
        value: *mut c_void,
        arg: i32,
        request: *mut c_void,
    ) -> i32;
}

#[cfg(target_os = "none")]
// SAFETY: The kernel linker retains this four-argument sysctl entry even
// without a caller in the driver. XNU supplies its current OID and request.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_hv_vmm_present_hook(
    oid: *mut c_void,
    _: *mut c_void,
    _: i32,
    request: *mut c_void,
) -> i32 {
    IDENTITY.present(
        |name| {
            // SAFETY: proc_selfname receives the exclusive 32-byte stack buffer.
            unsafe { kpi_proc_selfname(name.as_mut_ptr().cast(), name.len() as i32) }
        },
        |property, value| {
            // SAFETY: The C string is terminated. PE_get_default can fill one word.
            unsafe {
                kpi_PE_get_default(
                    property.as_ptr(),
                    core::ptr::from_mut(value).cast(),
                    core::mem::size_of_val(value) as u32,
                )
            };
        },
        |present| {
            // SAFETY: sysctl_handle_int borrows the integer only for this request.
            unsafe { kpi_sysctl_handle_int(oid, core::ptr::from_mut(present).cast(), 0, request) }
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
