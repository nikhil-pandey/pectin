//! 26B131 declarations from kernel/runtime/darwin_abi.hpp and nvstore_ean.hpp.
#![allow(unsafe_code, reason = "XNU imports and the kernel panic trap")]

use core::ffi::{c_char, c_void};
use core::mem::MaybeUninit;

pub(super) type Object = *mut c_void;
pub(super) type Bytes = *mut MaybeUninit<u8>;

// SAFETY: The kernel linker validates the XNU imports against the selected
// release. The journal methods are supplied by the linked startup store.
unsafe extern "C" {
    pub(super) static kpi_vtable_IONVRAMController: u64;
    pub(super) static kpi_vtable_OSMetaClass: u64;
    pub(super) static kpi_gMetaClass_IONVRAMController: u8;

    pub(super) fn kpi_IOBSDRegistryEntryForDeviceTree(path: *const c_char) -> Object;
    pub(super) fn kpi_IORegistryEntry_copyProperty(entry: Object, name: *const c_char) -> Object;
    pub(super) fn kpi_OSMetaClassBase_metaCast(object: Object, name: *const c_char) -> Object;
    pub(super) fn kpi_OSData_getLength(data: Object) -> u32;
    pub(super) fn kpi_OSData_getBytesNoCopy(data: Object) -> *const MaybeUninit<u8>;
    pub(super) fn kpi_OSObject_release(object: Object);
    pub(super) fn kpi_IOLockAlloc() -> Object;
    pub(super) fn kpi_IOLockLock(lock: Object);
    pub(super) fn kpi_IOLockUnlock(lock: Object);
    pub(super) fn kpi_IOMallocData(bytes: usize) -> Object;
    pub(super) fn kpi_IOFreeData(address: Object, bytes: usize);
    pub(super) fn kpi_OSMetaClass_ctor(
        meta: Object,
        name: *const c_char,
        parent: *const c_void,
        size: u32,
    );
    pub(super) fn kpi_OSMetaClass_instanceConstructed(meta: *const c_void);
    pub(super) fn kpi_IONVRAMController_ctor(service: Object, meta: *const c_void);
    pub(super) fn kpi_IONVRAMController_registerService(service: Object, options: u32);
    pub(super) fn kpi_IOService_getResourceService() -> Object;
    pub(super) fn kpi_IOService_init(service: Object, properties: Object) -> bool;
    pub(super) fn kpi_IOService_attach(service: Object, provider: Object) -> bool;
    pub(super) fn kpi_IOService_start(service: Object, provider: Object) -> bool;
    pub(super) fn kpi_IORegistryEntry_setName(entry: Object, name: *const c_char, plane: Object);
    pub(super) fn kpi_IORegistryEntry_setPropStr(
        entry: Object,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
    pub(super) fn kpi_IOLog(format: *const c_char, ...);

    pub(super) fn pectin_nv_is_persistent() -> bool;
    pub(super) fn pectin_nv_ean_write(owner: Object, key: u32, buf: Object, len: u32) -> i32;
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
