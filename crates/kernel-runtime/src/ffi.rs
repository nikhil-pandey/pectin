//! Startup calls and the kernel sysctl handler for macOS 26B131.
#![allow(
    unsafe_code,
    reason = "C linkage, synchronous Darwin KPIs and the kernel panic trap"
)]

use core::ffi::{c_char, c_void};

use crate::discovery::{self, IDENTITY};

// SAFETY: The BSD hook uses the original IOFindBSDRoot signature. The
// startup thread serializes discovery, retries and its borrowed outputs.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_find_bsd_root(
    name: *mut c_char,
    capacity: u32,
    device: *mut u32,
    flags: *mut u32,
) -> i32 {
    // SAFETY: XNU supplies these disjoint outputs for the complete lookup.
    unsafe { discovery::find(name, capacity, device, flags) }
}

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

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}

// SAFETY: The native expansion header owns this boot-lifetime service and
// supplies the only enabled-mask writer, on the startup thread.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_header_route(
    nub: *mut c_void,
    enabled: &mut u32,
    vector: u32,
    handler: pectin_driver_gpio::interrupts::Handler,
    argument: *mut c_void,
) -> bool {
    // SAFETY: controller.hpp installs permanent handlers and their arguments
    // before publishing the corresponding header services.
    unsafe { pectin_driver_gpio::interrupts::route(nub, enabled, vector, handler, argument) }
}

// SAFETY: Only the native header interrupt handlers use this scalar entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_header_acknowledge(vector: u32) {
    // SAFETY: Each handler supplies its own vector on the prepared bridge.
    unsafe { pectin_driver_gpio::interrupts::acknowledge(vector) }
}
