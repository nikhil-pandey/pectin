//! Process-lifetime handles used by the Metal device. The plug-in keeps
//! successful opens live even if a subsequent symbol lookup fails.
#![allow(
    unsafe_code,
    reason = "Darwin dlfcn.h handles and process symbol lookup"
)]

use core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

pub(crate) struct Library(*mut c_void);

impl Library {
    /// Darwin RTLD_DEFAULT searches the process's visible symbols.
    #[cfg(not(test))]
    pub(crate) const DEFAULT: Self = Self((-2isize) as *mut c_void);

    /// # Safety
    /// Supply the installed plug-in or framework's absolute path. Its
    /// initializers must be safe to run synchronously in this process.
    pub(crate) unsafe fn open(path: &CStr) -> Self {
        const LAZY_LOCAL: i32 = 0x1 | 0x4;
        // SAFETY: The path is terminated. Darwin retains the handle until
        // dlclose, which this plug-in deliberately never calls.
        Self(unsafe { dlopen(path.as_ptr(), LAZY_LOCAL) })
    }

    pub(crate) fn symbol(&self, name: &CStr) -> Option<*mut c_void> {
        if self.0.is_null() {
            return None;
        }
        // SAFETY: A non-null handle is an open image or RTLD_DEFAULT.
        // Only the typed consumer can call the returned address.
        let address = unsafe { dlsym(self.0, name.as_ptr()) };
        (!address.is_null()).then_some(address)
    }
}
