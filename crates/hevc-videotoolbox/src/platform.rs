//! Native calls shared by the provider and the C session comparisons.
use core::ffi::{c_char, c_void};

// SAFETY: IOKit/IOKitLib.h on LP64 uses 32-bit name ports, options and
// kern_return_t, 64-bit Mach VM addresses and sizes. mach/mach_init.h defines
// mach_task_self() as the process's libSystem task port.
// CoreFoundation consumes one retained image reference in CFRelease.
#[allow(unsafe_code, reason = "Native IOKit and CoreFoundation imports")]
unsafe extern "C" {
    pub(crate) fn CFRelease(image: *const c_void);
    pub(crate) static mut mach_task_self_: u32;
    pub(crate) fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    pub(crate) fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
    pub(crate) fn IOServiceOpen(service: u32, task: u32, kind: u32, conn: *mut u32) -> i32;
    pub(crate) fn IOObjectRelease(service: u32) -> i32;
    pub(crate) fn IOServiceClose(conn: u32) -> i32;
    pub(crate) fn IOConnectCallScalarMethod(
        conn: u32,
        selector: u32,
        input: *const u64,
        inputs: u32,
        output: *mut u64,
        outputs: *mut u32,
    ) -> i32;
    pub(crate) fn IOConnectCallStructMethod(
        conn: u32,
        selector: u32,
        input: *const c_void,
        bytes: usize,
        output: *mut c_void,
        capacity: *mut usize,
    ) -> i32;
    pub(crate) fn IOConnectCallMethod(
        conn: u32,
        selector: u32,
        input: *const u64,
        inputs: u32,
        message: *const c_void,
        bytes: usize,
        output: *mut u64,
        outputs: *mut u32,
        reply: *mut c_void,
        capacity: *mut usize,
    ) -> i32;
    pub(crate) fn IOConnectMapMemory64(
        conn: u32,
        handle: u32,
        task: u32,
        address: *mut u64,
        size: *mut u64,
        options: u32,
    ) -> i32;
    pub(crate) fn IOConnectUnmapMemory64(conn: u32, handle: u32, task: u32, address: u64) -> i32;
}
