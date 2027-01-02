//! 26B131 declarations from kernel/runtime/darwin_abi.hpp and smc_pi5.cpp.

use core::ffi::{c_char, c_void};
pub(super) type Object = *mut c_void;
type Text = *const c_char;

// SAFETY: The build verifies the kernel symbols and virtual indices. The
// two remaining Itanium functions are the live PCIe1 NVMe provider.
unsafe extern "C" {
    #[link_name = "_ZN6pectin4nvme9is_onlineEv"]
    pub(super) fn nvme_online() -> bool;
    #[link_name = "_ZN6pectin4nvme23read_temperature_millicEPj"]
    pub(super) fn nvme_temperature(out: *mut u32) -> bool;
    pub(super) static kpi_gMetaClass_IOUserClient: u8;
    pub(super) static kpi_gMetaClass_AppleSMC: u64;
    pub(super) static kpi_gMetaClass_IOService: u8;
    pub(super) static kpi_vtable_IOUserClient: u64;
    pub(super) static kpi_vtable_IOService: u64;
    pub(super) static kpi_vtable_OSMetaClass: u64;
    pub(super) static kpi_pwrbtn_gMetaClass_IOHIDEventService: u8;
    pub(super) static kpi_pwrbtn_vtable_IOHIDEventService: u64;
    pub(super) fn kpi_OSKextLoadKextWithIdentifier(name: Text) -> i32;
    pub(super) fn kpi_OSMetaClass_getClassSize(meta: *const c_void) -> u32;
    pub(super) fn kpi_OSMetaClass_ctor(meta: Object, name: Text, parent: *const c_void, size: u32);
    pub(super) fn kpi_OSMetaClass_instanceConstructed(meta: *const c_void);
    pub(super) fn kpi_IOMallocData(size: usize) -> Object;
    pub(super) fn kpi_IOFreeData(obj: Object, bytes: usize);
    pub(super) fn kpi_OSObject_release(obj: Object);
    pub(super) fn kpi_OSDictionary_getObject(table: Object, key: Text) -> Object;
    pub(super) fn kpi_IOUserClient_ctor(obj: Object, meta: *const c_void);
    pub(super) fn kpi_IOUserClient_initWithTask4(
        obj: Object,
        task: Object,
        security: Object,
        kind: u32,
        props: Object,
    ) -> bool;
    pub(super) fn kpi_IOService_ctor(obj: Object, meta: *const c_void);
    pub(super) fn kpi_IOService_init(obj: Object, properties: Object) -> bool;
    pub(super) fn kpi_IOService_attach(obj: Object, provider: Object) -> bool;
    pub(super) fn kpi_IOService_start(obj: Object, provider: Object) -> bool;
    pub(super) fn kpi_IOService_registerService(obj: Object, options: u32);
    pub(super) fn kpi_IOService_terminate(obj: Object, options: u32) -> bool;
    pub(super) fn kpi_IOService_getResourceService() -> Object;
    pub(super) fn kpi_IORegistryEntry_setName(entry: Object, name: Text, plane: Object);
    pub(super) fn kpi_IORegistryEntry_setPropBool(entry: Object, key: Text, value: bool) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropStr(entry: Object, key: Text, value: Text) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropU64(
        entry: Object,
        key: Text,
        value: u64,
        bits: u32,
    ) -> bool;
    pub(super) fn kpi_pwrbtn_IOWorkLoop_workLoop() -> Object;
    pub(super) fn kpi_pwrbtn_IOHIDEventService_handleStart(obj: Object, provider: Object) -> bool;
    pub(super) fn kpi_pwrbtn_IOHIDEventService_ctor(obj: Object, meta: *const c_void);
    pub(super) fn kpi_pwrbtn_IOHIDEventService_init(obj: Object, props: Object) -> bool;
    pub(super) fn kpi_pwrbtn_IOHIDEventService_start(obj: Object, provider: Object) -> bool;
    pub(super) fn kpi_pwrbtn_IOHIDEvent_temperatureEvent(
        timestamp: u64,
        level: i32,
        options: u32,
    ) -> Object;
    pub(super) fn kpi_mach_absolute_time() -> u64;
}
