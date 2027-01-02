//! Borrowed DeviceTree plane, retained entries and copied OSData properties.
#![allow(
    unsafe_code,
    reason = "26B131 IORegistry lookup and ownership contracts"
)]

use core::ffi::{CStr, c_char, c_void};
use core::ptr::{self, NonNull};

// SAFETY: These declarations match darwin_abi.hpp. fromPath and withBytes
// return either null or one owned reference. getPlane returns a borrowed plane.
unsafe extern "C" {
    fn kpi_IORegistryEntry_getPlane(name: *const c_char) -> *const c_void;
    fn kpi_IORegistryEntry_fromPath(
        path: *const c_char,
        plane: *const c_void,
        residual: *mut c_char,
        length: *mut i32,
        from: *mut c_void,
    ) -> *mut c_void;
    fn kpi_OSData_withBytes(data: *const c_void, length: u32) -> *mut c_void;
    fn kpi_IORegistryEntry_setPropObj(
        entry: *mut c_void,
        name: *const c_char,
        object: *mut c_void,
    ) -> bool;
    fn kpi_OSObject_release(object: *const c_void);
}

pub(super) struct Tree(*const c_void);
pub(super) struct Entry(NonNull<c_void>);

impl Tree {
    pub(super) fn get() -> Option<Self> {
        // SAFETY: The plane name is a static C string. A present plane lives
        // throughout the boot and does not transfer a reference to the caller.
        let plane = unsafe { kpi_IORegistryEntry_getPlane(c"IODeviceTree".as_ptr()) };
        (!plane.is_null()).then_some(Self(plane))
    }

    pub(super) fn lookup(&self, path: &CStr) -> Option<Entry> {
        // SAFETY: Resolve the terminated path from the root in this live
        // plane. Neither residual output is requested.
        let value = unsafe {
            kpi_IORegistryEntry_fromPath(
                path.as_ptr(),
                self.0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        NonNull::new(value).map(Entry)
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        // SAFETY: Only a successful fromPath creates this single owned reference.
        unsafe { kpi_OSObject_release(self.0.as_ptr()) };
    }
}

impl Entry {
    pub(super) fn data(&self, key: &CStr, bytes: &[u8]) {
        // SAFETY: The largest property is the 1 KiB EEPROM reply. OSData
        // copies the borrowed bytes synchronously. Release our reference
        // on either result from setPropObj, while the entry remains live.
        unsafe {
            let data = kpi_OSData_withBytes(bytes.as_ptr().cast(), bytes.len() as u32);
            if !data.is_null() {
                kpi_IORegistryEntry_setPropObj(self.0.as_ptr(), key.as_ptr(), data);
                kpi_OSObject_release(data);
            }
        }
    }

    // DeviceTree strings include the NUL. The existing DRAM vendor field
    // has a 16-byte minimum width, even for a shorter manufacturer name.
    pub(super) fn string(&self, key: &CStr, text: &[u8], minimum: usize) {
        let mut bytes = [0; 128];
        let mut length = 1;
        for (&byte, slot) in text.iter().zip(bytes.iter_mut().take(127)) {
            if byte == 0 {
                break;
            }
            *slot = byte;
            length += 1;
        }
        if length < minimum && minimum <= bytes.len() {
            length = minimum;
        }
        if let Some(value) = bytes.get(..length) {
            self.data(key, value);
        }
    }
}
