//! Early PL011 diagnostics discovery from platform/bcm2712/uart_log.hpp at 29bbbd5f.
#![allow(
    unsafe_code,
    reason = "XNU registry objects and shared native UART storage"
)]

use crate::controller::Object;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use pectin_kernel_iokit::Mapping;

const DEBUG: u64 = 0x10_7d00_1000;
pub(super) const HEADER: u64 = 0x1c_0003_0000;

/// The diagnostics writers retain this state, including their private lock.
#[repr(C)]
pub struct Console {
    port: Mapping,
    pub(super) physical: u64,
    lock: u32,
}

const _: () = {
    assert!(size_of::<Console>() == 32 && align_of::<Console>() == 8);
    assert!(offset_of!(Console, port) == 0 && offset_of!(Console, physical) == 16);
    assert!(offset_of!(Console, lock) == 24);
};

// SAFETY: These are the IORegistry, OSData and mapping functions declared
// by kernel/runtime/darwin_abi.hpp for the selected XNU release.
unsafe extern "C" {
    fn kpi_IOBSDRegistryEntryForDeviceTree(path: *const c_char) -> Object;
    fn kpi_IORegistryEntry_copyProperty(entry: Object, key: *const c_char) -> Object;
    fn kpi_OSMetaClassBase_metaCast(object: *const c_void, class: *const c_char) -> Object;
    fn kpi_OSData_getLength(data: *const c_void) -> u32;
    fn kpi_OSData_getBytesNoCopy(data: *const c_void) -> *const c_void;
    fn kpi_OSObject_release(object: *const c_void);
    fn kpi_ml_io_map(address: u64, bytes: u64) -> usize;
}

/// # Safety
/// Lend the native diagnostics state exclusively on the startup thread
/// before publishing services that can log through it.
pub unsafe fn prepare_console(console: *mut Console) {
    // SAFETY: A successful lookup and property copy each return one
    // retained object. The OSData bytes are live until its release and
    // need not be naturally aligned. The Apple tree stores two u64 words.
    unsafe {
        let node = kpi_IOBSDRegistryEntryForDeviceTree(c"/arm-io/uart0".as_ptr());
        if node.is_null() {
            return;
        }
        let reg = kpi_IORegistryEntry_copyProperty(node, c"reg".as_ptr());
        kpi_OSObject_release(node);
        if reg.is_null() {
            return;
        }
        let mut range = [0u64; 2];
        if !kpi_OSMetaClassBase_metaCast(reg, c"OSData".as_ptr()).is_null()
            && kpi_OSData_getLength(reg) as usize == size_of_val(&range)
        {
            range = kpi_OSData_getBytesNoCopy(reg)
                .cast::<[u64; 2]>()
                .read_unaligned();
        }
        kpi_OSObject_release(reg);
        let physical = range[0].wrapping_add(1 << 36);
        if matches!(physical, DEBUG | HEADER)
            && range[1] == 4096
            && (*console)
                .port
                .map(physical, 0x100, |start, bytes| kpi_ml_io_map(start, bytes))
            && (*console).port.read32(0x30) & 0x101 == 0x101
        {
            (*console).physical = physical;
        }
    }
}
