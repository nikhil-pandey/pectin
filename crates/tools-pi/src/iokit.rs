//! IOService-plane traversal shared by the storage and expansion header probes.
#![allow(unsafe_code, reason = "Darwin IOKitLib.h service ownership")]

use std::ffi::{CStr, c_char, c_void};

// SAFETY: IOKitLib.h uses 32-bit Mach object names, boolean_t and return
// codes. Every successful match or parent lookup returns one owned reference.
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
    fn IORegistryEntryGetParentEntry(entry: u32, plane: *const c_char, parent: &mut u32) -> i32;
    fn IOObjectConformsTo(object: u32, class: *const c_char) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
}

pub(crate) struct Service(u32);

impl Service {
    /// # Safety
    /// Transfer one fresh matching dictionary from IOKit, or null on failure.
    pub(crate) unsafe fn matching(dictionary: *mut c_void) -> Option<Self> {
        if dictionary.is_null() {
            return None;
        }
        // SAFETY: The caller transferred the dictionary reference for this
        // lookup to consume. Zero selects kIOMainPortDefault.
        let service = unsafe { IOServiceGetMatchingService(0, dictionary) };
        (service != 0).then(|| Self(service))
    }

    pub(crate) fn port(&self) -> u32 {
        self.0
    }

    pub(crate) fn parent(&self) -> Option<Self> {
        let mut parent = 0;
        // SAFETY: The service stays live while the synchronous lookup writes
        // one Mach port. kIOServicePlane is the IOService registry plane.
        let status =
            unsafe { IORegistryEntryGetParentEntry(self.0, c"IOService".as_ptr(), &mut parent) };
        (status == 0 && parent != 0).then(|| Self(parent))
    }

    pub(crate) fn conforms(&self, class: &CStr) -> bool {
        // SAFETY: Both the port and the NUL-terminated name outlive the lookup.
        unsafe { IOObjectConformsTo(self.0, class.as_ptr()) != 0 }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: Exactly one reference belongs to this wrapper.
        unsafe { IOObjectRelease(self.0) };
    }
}
