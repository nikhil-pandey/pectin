//! Native XNU and boot-media entry points used by the EAN service. The hosted workload
//! uses Rust methods on its own objects instead.
use super::Object;
use core::ffi::{c_char, c_void};

// SAFETY: All signatures follow kernel/runtime/darwin_abi.hpp. The native
// symbol table and synthetic link both check the required imports.
unsafe extern "C" {
    #[link_name = "kpi_IOLockAlloc"]
    pub(super) fn create() -> Object;
    #[link_name = "kpi_IOLockFree"]
    pub(super) fn free(lock: Object);
    #[link_name = "kpi_IOLockLock"]
    pub(super) fn acquire(lock: Object);
    #[link_name = "kpi_IOLockUnlock"]
    pub(super) fn unlock(lock: Object);
    #[link_name = "kpi_IOLockSleepDeadline"]
    pub(super) fn sleep(lock: Object, event: Object, deadline: u64, kind: u32) -> i32;
    #[link_name = "kpi_IOLockWakeup"]
    pub(super) fn wake(lock: Object, event: Object, one: bool);
    #[link_name = "kpi_mach_absolute_time"]
    pub(super) fn now() -> u64;
    #[link_name = "kpi_nanoseconds_to_absolutetime"]
    pub(super) fn to_absolute(ns: u64, ticks: *mut u64);
    #[link_name = "kpi_IOCreateThread"]
    pub(super) fn create_thread(callback: unsafe extern "C" fn(Object), arg: Object) -> Object;
    #[link_name = "_ZN6pectin7bootdev15booted_from_usbEv"]
    pub(super) fn usb() -> bool;
    #[link_name = "kpi_IOMallocData"]
    pub(super) fn allocate(bytes: usize) -> Object;
    #[link_name = "kpi_IOFreeData"]
    pub(super) fn deallocate(data: Object, bytes: usize);
    #[link_name = "kpi_IOMemoryDescriptor_getLength"]
    pub(super) fn length(descriptor: Object) -> u64;
    #[link_name = "kpi_IOMemoryDescriptor_readBytes"]
    pub(super) fn read_descriptor(descriptor: Object, offset: u64, data: *mut u8, len: u64) -> u64;
    #[link_name = "kpi_IOMemoryDescriptor_writeBytes"]
    pub(super) fn write_descriptor(
        descriptor: Object,
        offset: u64,
        data: *const u8,
        len: u64,
    ) -> u64;
    #[link_name = "kpi_nv_gMetaClass_AppleNVMeEAN"]
    pub(super) static PARENT: u8;
    #[link_name = "kpi_vtable_OSMetaClass"]
    pub(super) static META: u64;
    #[link_name = "kpi_vtable_IOService"]
    pub(super) static SERVICE: u64;
    #[link_name = "kpi_OSMetaClass_ctor"]
    pub(super) fn meta_ctor(meta: Object, name: *const c_char, parent: *const c_void, bytes: u32);
    #[link_name = "kpi_OSMetaClass_instanceConstructed"]
    pub(super) fn constructed(meta: *const c_void);
    #[link_name = "kpi_IOService_getResourceService"]
    pub(super) fn resources() -> Object;
    #[link_name = "kpi_IOService_ctor"]
    pub(super) fn service_ctor(service: Object, meta: *const c_void);
    #[link_name = "kpi_IOService_init"]
    pub(super) fn init(service: Object, dict: Object) -> bool;
    #[link_name = "kpi_IOService_attach"]
    pub(super) fn attach(service: Object, provider: Object) -> bool;
    #[link_name = "kpi_IOService_start"]
    pub(super) fn start(service: Object, provider: Object) -> bool;
    #[link_name = "kpi_IOService_registerService"]
    pub(super) fn register(service: Object, options: u32);
    #[link_name = "kpi_IORegistryEntry_setName"]
    pub(super) fn set_name(service: Object, name: *const c_char, plane: *const c_void);
    #[link_name = "kpi_IORegistryEntry_setPropStr"]
    pub(super) fn set_string(service: Object, key: *const c_char, value: *const c_char) -> bool;
}

pub(super) use pectin_kernel_iokit::with_module;
