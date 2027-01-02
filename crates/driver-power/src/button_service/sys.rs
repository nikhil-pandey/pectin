//! IOHIDFamily and platform bindings from pwrbtn_bcm2712.cpp at 120255f4.

use core::ffi::{c_char, c_void};

pub(super) type Object = *mut c_void;
type Text = *const c_char;
type Interrupt = unsafe extern "C" fn(Object, Object, Object, i32);
type Timer = unsafe extern "C" fn(Object, Object);

// SAFETY: These declarations match darwin_abi.hpp and the 26B131 IOHID
// symbols selected by tools-kernel-pack. The vtables include their ABI prefix.
unsafe extern "C" {
    pub(super) static kpi_pwrbtn_vtable_IOHIDEventService: u64;
    pub(super) static kpi_pwrbtn_gMetaClass_IOHIDEventService: u8;
    pub(super) static kpi_vtable_OSMetaClass: u64;
    pub(super) fn kpi_OSKextLoadKextWithIdentifier(name: Text) -> i32;
    pub(super) fn kpi_OSMetaClass_getClassSize(meta: *const c_void) -> u32;
    pub(super) fn kpi_OSMetaClass_ctor(meta: Object, name: Text, parent: *const c_void, bytes: u32);
    pub(super) fn kpi_OSMetaClass_instanceConstructed(meta: *const c_void);
    pub(super) fn kpi_IOMallocData(bytes: usize) -> Object;
    pub(super) fn kpi_OSObject_release(obj: Object);
    pub(super) fn kpi_pwrbtn_IOHIDEventService_ctor(obj: Object, meta: *const c_void);
    pub(super) fn kpi_pwrbtn_IOHIDEventService_init(obj: Object, props: Object) -> bool;
    pub(super) fn kpi_pwrbtn_IOHIDEventService_start(obj: Object, provider: Object) -> bool;
    pub(super) fn kpi_pwrbtn_IOHIDEventService_handleStart(obj: Object, provider: Object) -> bool;
    pub(super) fn kpi_pwrbtn_IOHIDEventService_dispatchEvent(
        obj: Object,
        event: Object,
        options: u32,
    );
    pub(super) fn kpi_pwrbtn_IOHIDEvent_keyboardEvent(
        time: u64,
        page: u32,
        usage: u32,
        down: bool,
        options: u32,
    ) -> Object;
    pub(super) fn kpi_pwrbtn_IOHIDEvent_getIntegerValue(
        event: Object,
        field: u32,
        options: u32,
    ) -> i64;
    pub(super) fn kpi_pwrbtn_IOWorkLoop_workLoop() -> Object;
    pub(super) fn kpi_IOTimerEventSource_create(
        options: u32,
        owner: Object,
        handler: Timer,
    ) -> Object;
    pub(super) fn kpi_IOTimerEventSource_setTimeoutMS(timer: Object, period: u32) -> i32;
    pub(super) fn kpi_IOWorkLoop_addEventSource(work_loop: Object, timer: Object) -> i32;
    pub(super) fn kpi_IORegistryEntry_setName(entry: Object, name: Text, plane: Object);
    pub(super) fn kpi_IORegistryEntry_setPropBool(entry: Object, key: Text, value: bool) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropStr(entry: Object, key: Text, value: Text) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropU64(
        entry: Object,
        key: Text,
        value: u64,
        bits: u32,
    ) -> bool;
    pub(super) fn kpi_IOBSDRegistryEntryForDeviceTree(path: Text) -> Object;
    pub(super) fn kpi_OSMetaClassBase_metaCast(entry: Object, name: Text) -> Object;
    pub(super) fn kpi_IOService_registerInterrupt(
        service: Object,
        index: i32,
        target: Object,
        handler: Interrupt,
        context: Object,
    ) -> i32;
    pub(super) fn kpi_IOService_enableInterrupt(service: Object, index: i32) -> i32;
    pub(super) fn kpi_IOService_unregisterInterrupt(service: Object, index: i32) -> i32;
    pub(super) fn kpi_IOService_getResourceService() -> Object;
    pub(super) fn kpi_IOService_attach(service: Object, provider: Object) -> bool;
    pub(super) fn kpi_PE_parse_boot_argn(name: Text, out: Object, bytes: i32) -> i32;
    pub(super) fn kpi_ml_io_map(base: u64, length: u64) -> usize;
    pub(super) fn kpi_clock_get_uptime(time: *mut u64);
    pub(super) fn kpi_absolutetime_to_nanoseconds(time: u64, ns: *mut u64);
    pub(super) fn kpi_nanoseconds_to_absolutetime(ns: u64, time: *mut u64);
    pub(super) fn kpi_mach_absolute_time() -> u64;
}
