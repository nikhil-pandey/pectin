//! Compiler and cache lifetimes from the device comparison at e6314fdb.
//! The real Mesa identity probe runs before any of these operations.
use crate::abi::{Device, DeviceInfo};
use core::cell::RefCell;
use core::ffi::c_void;
use core::ptr::null;
use std::thread_local;

#[derive(Default)]
pub(crate) struct Compiler {
    pub reject: bool,
    pub refs: u32,
    pub inits: u32,
    pub frees: u32,
    pub cache_frees: u32,
    pub info: *const DeviceInfo,
}

// Only the main workload gets as far as the compiler. The four probe
// workers stop at V3D 4.2, before acquiring any GLSL reference.
thread_local! {
    static STATE: RefCell<Compiler> = RefCell::default();
}
static COMPILER: u32 = 1;

pub(crate) fn state<R>(inspect: impl FnOnce(&mut Compiler) -> R) -> R {
    STATE.with_borrow_mut(inspect)
}

pub(super) fn glsl_type_singleton_init_or_ref() {
    state(|s| s.refs += 1);
}

pub(super) fn glsl_type_singleton_decref() {
    state(|s| {
        assert_ne!(s.refs, 0);
        s.refs -= 1;
    });
}

/// # Safety
/// The initialized Mesa record stays live through cache and compiler teardown.
pub(super) unsafe fn v3d_compiler_init(
    info: *const DeviceInfo,
    inline_buffers: u32,
) -> *const c_void {
    state(|s| {
        assert_ne!(s.refs, 0);
        assert!(!info.is_null());
        // SAFETY: The caller retains the result of a successful Mesa probe.
        assert_eq!(unsafe { (*info).version }, 71);
        assert_eq!(inline_buffers, 0);
        s.inits += 1;
        s.info = info;
        if s.reject {
            null()
        } else {
            (&raw const COMPILER).cast()
        }
    })
}

pub(super) fn v3d_compiler_free(compiler: *const c_void) {
    state(|s| {
        assert!(s.refs != 0 && s.cache_frees != 0);
        assert_eq!(compiler, (&raw const COMPILER).cast());
        s.frees += 1;
    });
}

/// # Safety
/// The device is live until its compiler and cache have been released.
pub(super) unsafe fn free_cache(dev: *mut Device) {
    state(|s| {
        // SAFETY: The device owns this record through the entire cache release.
        assert_eq!(unsafe { (*dev).devinfo.cast_const() }, s.info);
        assert_eq!(s.frees, 0);
        s.cache_frees += 1;
    });
}
