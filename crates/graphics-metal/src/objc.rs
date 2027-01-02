//! Exact class checks and ownership for the manually reference-counted Metal device.
#![allow(
    unsafe_code,
    reason = "libobjc and the device's Objective-C object slots"
)]

use core::ffi::{CStr, c_char, c_void};
use core::ptr::null_mut;

pub(crate) type Object = *mut c_void;

// The arm64 and x86_64 builds of the original encoder both lower [object
// retain] and [object release] to these libobjc calls, including nil receivers.
unsafe extern "C" {
    fn object_getClassName(object: Object) -> *const c_char;
    #[link_name = "objc_retain"]
    pub(crate) fn retain(object: Object) -> Object;
    #[link_name = "objc_release"]
    pub(crate) fn release(object: Object);
}

/// # Safety
/// The receiver must be nil or live through the class lookup.
pub(crate) unsafe fn is_class(object: Object, expected: &CStr) -> bool {
    if object.is_null() {
        return false;
    }
    // SAFETY: The receiver is live. The runtime owns the terminated class name.
    let name = unsafe { object_getClassName(object) };
    // SAFETY: The name remains valid for this comparison.
    !name.is_null() && unsafe { CStr::from_ptr(name) == expected }
}

/// # Safety
/// Supply a live object or nil and a terminated class name.
// SAFETY: native/encoder.h declares the device's exact-name test.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_is_cls(object: Object, expected: *const c_char) -> bool {
    // SAFETY: The caller keeps both arguments valid for this lookup.
    unsafe { is_class(object, CStr::from_ptr(expected)) }
}

/// # Safety
/// Supply a writable binding holding nil or one owned reference. The new
/// object must stay live through retain. A null name accepts any class.
// SAFETY: native/encoder.h declares this binding to the non-ARC device.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_assign_retained(
    slot: *mut Object,
    object: Object,
    name: *const c_char,
) {
    // SAFETY: The optional name is terminated and the receiver is live or nil.
    let accepted =
        !object.is_null() && (name.is_null() || unsafe { is_class(object, CStr::from_ptr(name)) });
    let next = if accepted {
        // SAFETY: Take the new reference before replacing even the same object.
        unsafe { retain(object) }
    } else {
        null_mut()
    };
    // SAFETY: The old reference becomes ours only after publishing the new binding.
    let old = unsafe { slot.replace(next) };
    if !old.is_null() {
        // SAFETY: No slot borrow spans the receiver's possible deallocation.
        unsafe { release(old) };
    }
}
