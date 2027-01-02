//! XNU types and imports from kernel/runtime/darwin_abi.hpp for 26B131.
#![allow(unsafe_code, reason = "XNU declarations and IOLog ABI")]

use core::ffi::{c_char, c_void};
use core::mem::offset_of;

pub(super) type Object = *mut c_void;
pub(super) type Handler = unsafe extern "C" fn(*mut Oid, Object, i32, *mut Request) -> i32;

#[repr(C)]
pub(super) struct Oid {
    pub parent: Object,
    pub link: Object,
    pub number: i32,
    pub kind: u32,
    pub arg1: Object,
    pub arg2: i32,
    pub name: *const c_char,
    pub handler: Handler,
    pub format: *const c_char,
    pub description: *const c_char,
    pub version: i32,
    pub refcount: i32,
}

#[repr(C)]
pub(super) struct Request {
    process: Object,
    lock: i32,
    oldptr: u64,
    pub oldlen: usize,
    oldidx: usize,
    oldfunc: Object,
    pub newptr: u64,
    newlen: usize,
    newidx: usize,
    newfunc: Object,
}

const _: () = {
    assert!(size_of::<Oid>() == 80 && align_of::<Oid>() == 8);
    assert!(offset_of!(Oid, name) == 40 && offset_of!(Oid, handler) == 48);
    assert!(offset_of!(Oid, version) == 72);
    assert!(size_of::<Request>() == 80 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, oldlen) == 24 && offset_of!(Request, newptr) == 48);
};

// SAFETY: The driver linker checks the complete import set against the
// matching kernel and the release-specific KPI declarations.
unsafe extern "C" {
    pub(super) static kpi_vtable_IORTC: u64;
    pub(super) static kpi_gMetaClass_IORTC: u8;
    pub(super) static mut kpi_sysctl__kern_children: u8;
    pub(super) static mut kpi_pl031_sysctl_monotonicclock: Oid;
    pub(super) static mut kpi_pl031_sysctl_monotonicclock_usecs: Oid;

    pub(super) fn kpi_PE_parse_boot_argn(arg: *const c_char, value: Object, len: i32) -> i32;
    pub(super) fn kpi_IOService_getResourceService() -> Object;
    pub(super) fn kpi_IOLockAlloc() -> Object;
    pub(super) fn kpi_IOLockLock(lock: Object);
    pub(super) fn kpi_IOLockUnlock(lock: Object);
    pub(super) fn kpi_IORTC_ctor(service: Object, meta: *const c_void);
    pub(super) fn kpi_IOService_serviceMatching(name: *const c_char, table: Object) -> Object;
    pub(super) fn kpi_IOService_copyMatchingService(table: Object) -> Object;
    pub(super) fn kpi_OSObject_release(object: Object);
    pub(super) fn kpi_IOService_terminate(service: Object, options: u32) -> bool;
    pub(super) fn kpi_IORegistryEntry_setName(entry: Object, name: *const c_char, plane: Object);
    pub(super) fn kpi_IORegistryEntry_setPropStr(
        entry: Object,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropBool(
        entry: Object,
        key: *const c_char,
        value: bool,
    ) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropU64(
        entry: Object,
        key: *const c_char,
        value: u64,
        bits: u32,
    ) -> bool;
    pub(super) fn kpi_IOService_start(service: Object, provider: Object) -> bool;
    pub(super) fn kpi_IOService_registerService(service: Object, options: u32);
    pub(super) fn kpi_IOService_publishResource(name: *const c_char, service: Object);
    pub(super) fn kpi_clock_initialize_calendar();
    pub(super) fn kpi_clock_get_uptime(result: *mut u64);
    pub(super) fn kpi_absolutetime_to_nanoseconds(absolute: u64, result: *mut u64);
    pub(super) fn kpi_mach_absolute_time() -> u64;
    pub(super) fn kpi_mach_continuous_time() -> u64;
    pub(super) fn kpi_kernel_sysctlbyname(
        name: *const c_char,
        old: Object,
        len: *mut usize,
        new: Object,
        newlen: usize,
    ) -> i32;
    pub(super) fn kpi_sysctl_handle_quad(
        oid: *mut Oid,
        value: Object,
        arg: i32,
        req: *mut Request,
    ) -> i32;
    pub(super) fn kpi_sysctl_handle_opaque(
        oid: *mut Oid,
        value: Object,
        size: i32,
        req: *mut Request,
    ) -> i32;
    pub(super) fn kpi_sysctl_register_oid(oid: *mut Oid);
    pub(super) fn kpi_sysctl_unregister_oid(oid: *mut Oid);

    #[cfg(not(target_os = "none"))]
    pub(super) fn kpi_IOLog(format: *const c_char, ...);
}

// Call from an unsafe block with each value matching the specified format.
// Darwin expects the anonymous arguments on the stack. The freestanding ELF
// compiler otherwise passes them in registers.
macro_rules! log {
    ($format:expr $(, $argument:expr)* $(,)?) => {{
        #[cfg(target_os = "none")]
        pectin_kernel_iokit::log_words($format, &[$($argument as u64),*]);
        #[cfg(not(target_os = "none"))]
        crate::kpi::kpi_IOLog($format.as_ptr() $(, $argument)*);
    }};
}
pub(super) use log;
