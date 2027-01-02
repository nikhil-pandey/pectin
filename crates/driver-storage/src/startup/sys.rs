//! Native objects and calls from kernel/runtime/darwin_abi.hpp.
use super::Object;
use core::ffi::{c_char, c_int, c_void};

type Borrow = *const c_void;
type Text = *const c_char;

// SAFETY: The synthetic and release links check these XNU imports. The
// storage module holds each descriptor, map and property through its use.
unsafe extern "C" {
    pub(super) static kpi_gIOServicePlane: Borrow;
    pub(super) fn kpi_PE_parse_boot_argn(key: Text, output: Object, length: c_int) -> c_int;
    pub(super) fn kpi_IOService_getPlatform() -> Object;
    pub(super) fn kpi_IORegistryEntry_setPropStr(_: Object, _: Text, _: Text) -> bool;
    pub(super) fn kpi_IORegistryEntry_setPropU64(_: Object, _: Text, _: u64, _: u32) -> bool;
    pub(super) fn kpi_IORegistryEntry_copyParentEntry(_: Borrow, _: Borrow) -> Object;
    pub(super) fn kpi_IOCreateThread(_: unsafe extern "C" fn(Object), _: Object) -> Object;
    pub(super) fn kpi_IOExitThread();
    pub(super) fn kpi_IOSleep(_: u32);
    pub(super) fn kpi_IOBSDRegistryEntryForDeviceTree(path: Text) -> Object;
    pub(super) fn kpi_IORegistryEntry_copyProperty(entry: Borrow, key: Text) -> Object;
    pub(super) fn kpi_OSMetaClassBase_metaCast(value: Borrow, name: Text) -> Object;
    pub(super) fn kpi_OSData_getBytesNoCopy(_: Borrow) -> Borrow;
    pub(super) fn kpi_OSData_getLength(_: Borrow) -> u32;
    pub(super) fn kpi_OSObject_release(_: Borrow);
    pub(super) fn kpi_OSObject_retain(_: Borrow);
    pub(super) fn kpi_IOMemoryDescriptor_withPhysicalAddress(
        base: u64,
        length: u64,
        _: u32,
    ) -> Object;
    pub(super) fn kpi_IOMemoryDescriptor_map(memory: Object, _: u32) -> Object;
    pub(super) fn kpi_IOMemoryMap_getVirtualAddress(mapping: Object) -> usize;
    pub(super) fn kpi_IOMallocData(n: usize) -> Object;
    pub(super) fn kpi_IOFreeData(data: Object, _: usize);
    pub(super) fn kpi_uuid_parse(text: Text, out: *mut [u8; 16]) -> c_int;
    pub(super) fn kpi_OSData_withBytes(data: Borrow, len: u32) -> Object;
    pub(super) fn kpi_IORegistryEntry_setPropObj(entry: Object, key: Text, _: Object) -> bool;
    pub(super) fn kpi_IOService_serviceMatching(name: Text, _: Object) -> Object;
    pub(super) fn kpi_OSDictionary_withCapacity(_: u32) -> Object;
    pub(super) fn kpi_OSString_withCString(text: Text) -> Object;
    pub(super) fn kpi_OSDictionary_setObject(_: Object, key: Text, value: Borrow) -> bool;
    pub(super) fn kpi_IOBSDNameMatching(_: Text) -> Object;
    pub(super) fn kpi_IOService_getMatchingServices(_: Object) -> Object;
    pub(super) fn kpi_OSCollectionIterator_getNextObject(_: Object) -> Object;
    pub(super) fn kpi_IORegistryEntry_getRegistryEntryID(_: Object) -> u64;
    pub(super) fn kpi_OSString_getCStringNoCopy(_: Borrow) -> Text;
}
