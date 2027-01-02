//! XNU and boot-media calls used during startup disk matching.
use super::Object;
use core::ffi::c_char;

// SAFETY: Exact declarations from darwin_abi.hpp and boot_device.hpp.
// Copy operations return owned references. The OSString and iterator
// methods lend objects only until the owner is released.
unsafe extern "C" {
    #[link_name = "_ZN6pectin7bootdev24copy_root_media_matchingEPcm"]
    pub(super) fn root_matching(label: *mut c_char, length: usize) -> Object;
    #[link_name = "kpi_PE_parse_boot_argn"]
    pub(in crate::ffi::store) fn read_arg(name: *const c_char, out: Object, len: i32) -> i32;
    #[link_name = "kpi_IOBSDRegistryEntryForDeviceTree"]
    pub(super) fn chosen(path: *const c_char) -> Object;
    #[link_name = "kpi_IOBSDNameMatching"]
    pub(super) fn bsd(name: *const c_char) -> Object;
    #[link_name = "kpi_IOService_getMatchingServices"]
    pub(super) fn matching(dict: Object) -> Object;
    #[link_name = "kpi_OSCollectionIterator_getNextObject"]
    pub(super) fn next(collection: Object) -> Object;
    #[link_name = "kpi_OSMetaClassBase_metaCast"]
    pub(super) fn cast(object: Object, name: *const c_char) -> Object;
    #[link_name = "kpi_IORegistryEntry_copyParentEntry"]
    pub(super) fn parent(entry: Object, plane: Object) -> Object;
    #[link_name = "kpi_IORegistryEntry_isParent"]
    pub(super) fn sole(entry: Object, parent: Object, plane: Object, only: bool) -> bool;
    #[link_name = "kpi_IORegistryEntry_copyProperty"]
    pub(super) fn property(entry: Object, key: *const c_char) -> Object;
    #[link_name = "kpi_OSString_getCStringNoCopy"]
    pub(super) fn string(object: Object) -> *const c_char;
    #[link_name = "kpi_uuid_parse"]
    pub(super) fn parse(input: *const c_char, output: *mut u8) -> i32;
    #[link_name = "kpi_IORegistryEntry_getRegistryEntryID"]
    pub(super) fn entry_id(entry: Object) -> u64;
    #[link_name = "kpi_OSObject_retain"]
    pub(super) fn retain(object: Object);
    #[link_name = "kpi_OSObject_release"]
    pub(super) fn release_object(object: Object);
    static kpi_gIOServicePlane: Object;
    fn kpi_IOSleep(milliseconds: u32);
    fn kpi_clock_get_uptime(ticks: *mut u64);
    fn kpi_absolutetime_to_nanoseconds(ticks: u64, ns: *mut u64);
}

pub(super) unsafe fn plane() -> Object {
    // SAFETY: The registry plane is permanent by driver entry.
    unsafe { kpi_gIOServicePlane }
}

pub(in crate::ffi::store) fn now_us() -> u64 {
    let mut ticks = 0;
    let mut ns = 0;
    // SAFETY: The time conversion writes only these exclusive stack words.
    unsafe {
        kpi_clock_get_uptime(&mut ticks);
        kpi_absolutetime_to_nanoseconds(ticks, &mut ns);
    }
    ns / 1000
}

pub(super) fn delay(ms: u32) {
    // SAFETY: Called only by the startup probe thread before the lock.
    unsafe { kpi_IOSleep(ms) };
}
