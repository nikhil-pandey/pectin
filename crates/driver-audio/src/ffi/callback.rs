// SPDX-License-Identifier: MIT
//! Callback publication from drivers/audio/hdmi_audio_bcm2712.cpp at 6eb0a91a.

use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

// Store the address of an immutable, static function pointer. This keeps
// the original two atomic slots without converting a code pointer to data.
pub(crate) struct Callback<T> {
    handler: AtomicPtr<T>,
    context: AtomicPtr<c_void>,
}

impl<T: Sync + 'static> Callback<T> {
    pub(crate) const fn new() -> Self {
        Self {
            handler: AtomicPtr::new(ptr::null_mut()),
            context: AtomicPtr::new(ptr::null_mut()),
        }
    }

    pub(crate) fn register(&self, handler: Option<&'static T>, context: *mut c_void) {
        let address = handler.map_or(ptr::null_mut(), |value| ptr::from_ref(value).cast_mut());
        self.context.store(context, Ordering::Relaxed);
        self.handler.store(address, Ordering::Release);
    }

    pub(crate) fn deliver(&self, call: impl FnOnce(&T, *mut c_void)) {
        let address = self.handler.load(Ordering::Acquire);
        if !address.is_null() {
            let context = self.context.load(Ordering::Relaxed);
            // SAFETY: Every non-null handler came from an immutable static
            // reference. Clearing a registration cannot end its lifetime.
            call(unsafe { &*address }, context);
        }
    }
}
