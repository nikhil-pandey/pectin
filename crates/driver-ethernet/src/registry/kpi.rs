//! IOService and IOEthernetInterface declarations from kernel/runtime/darwin_abi.hpp.
use core::ffi::{c_char, c_void};

pub(super) type Object = *mut c_void;

// SAFETY: These are the C entry points and symbol addresses verified for
// 26B131. The kernel build checks the exact set of linked imports.
unsafe extern "C" {
    pub(super) static kpi_gMetaClass_IOService: u64;
    pub(super) static kpi_gMetaClass_IOEthernetInterface: u64;
    pub(super) static kpi_vtable_OSMetaClass: u64;
    pub(super) static kpi_vtable_IOService: u64;
    pub(super) static kpi_vtable_IOEthernetInterface: u64;

    pub(super) fn kpi_OSKextLoadKextWithIdentifier(name: *const c_char) -> i32;
    pub(super) fn kpi_IOMallocData(bytes: usize) -> Object;
    pub(super) fn kpi_OSMetaClass_ctor(
        class: Object,
        name: *const c_char,
        parent: *const c_void,
        bytes: u32,
    );
    pub(super) fn kpi_OSMetaClass_instanceConstructed(class: *const c_void);
    pub(super) fn kpi_IOService_ctor(service: Object, class: *const c_void);
    pub(super) fn kpi_IOEthernetInterface_ctor(interface: Object, class: *const c_void);
    pub(super) fn kpi_IOService_init(service: Object, properties: Object) -> bool;
    pub(super) fn kpi_IOService_attach(service: Object, provider: Object) -> bool;
    pub(super) fn kpi_IOService_start(service: Object, provider: Object) -> bool;
    pub(super) fn kpi_IOService_registerService(service: Object, options: u32);

    pub(super) fn kpi_OSData_withBytes(bytes: *const c_void, len: u32) -> Object;
    pub(super) fn kpi_OSNumber_withNumber(value: u64, bits: u32) -> Object;
    pub(super) fn kpi_OSDictionary_withCapacity(capacity: u32) -> Object;
    pub(super) fn kpi_OSDictionary_setObject(
        dict: Object,
        key: *const c_char,
        value: *const c_void,
    ) -> bool;
    pub(super) fn kpi_OSObject_release(object: *const c_void);
    pub(super) fn kpi_IORegistryEntry_setName(
        service: Object,
        name: *const c_char,
        plane: *const c_void,
    );
    pub(super) fn kpi_IORegistryEntry_setPropBool(
        service: Object,
        key: *const c_char,
        value: bool,
    ) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropObj(
        service: Object,
        key: *const c_char,
        value: Object,
    ) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropStr(
        service: Object,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropU64(
        service: Object,
        key: *const c_char,
        value: u64,
        bits: u32,
    ) -> bool;
}
