// SPDX-License-Identifier: MIT
//! Synchronous descriptor operations in native/storage.hpp.
#![allow(unsafe_code, reason = "Darwin IOKit calls and mapped pixel addresses")]

use crate::storage::{Buffers, Storage};
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use core::ptr::NonNull;

type Descriptor = NonNull<c_void>;
type ScanoutStorage = Storage<Descriptor>;

#[repr(C)]
pub struct Operations {
    allocate: unsafe extern "C" fn(u32, usize, usize) -> *mut c_void,
    prepare: unsafe extern "C" fn(*mut c_void, u32) -> i32,
    segment: unsafe extern "C" fn(*mut c_void, u64, &mut u64, u32) -> u64,
    mapping: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    zero: unsafe extern "C" fn(*mut c_void, usize),
    barrier: unsafe extern "C" fn(),
    complete: unsafe extern "C" fn(*mut c_void, u32) -> i32,
    release: unsafe extern "C" fn(*const c_void),
}

const _: () = {
    assert!(size_of::<ScanoutStorage>() == 32 && align_of::<ScanoutStorage>() == 8);
    assert!(
        offset_of!(ScanoutStorage, descriptor) == 0 && offset_of!(ScanoutStorage, physical) == 8
    );
    assert!(offset_of!(ScanoutStorage, pixels) == 16 && offset_of!(ScanoutStorage, size) == 24);
    assert!(size_of::<Operations>() == 64 && align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, allocate) == 0 && offset_of!(Operations, prepare) == 8);
    assert!(offset_of!(Operations, segment) == 16 && offset_of!(Operations, mapping) == 24);
    assert!(offset_of!(Operations, zero) == 32 && offset_of!(Operations, barrier) == 40);
    assert!(offset_of!(Operations, complete) == 48 && offset_of!(Operations, release) == 56);
};

// Only the entry points below pair the native callbacks with a storage record.
struct Native<'a>(&'a Operations);

impl Buffers for Native<'_> {
    type Descriptor = Descriptor;

    fn allocate(&mut self, flags: u32, capacity: usize, alignment: usize) -> Option<Descriptor> {
        // SAFETY: The validated request uses the fixed IOKit direction and cache flags.
        NonNull::new(unsafe { (self.0.allocate)(flags, capacity, alignment) })
    }

    fn prepare(&mut self, descriptor: Descriptor, direction: u32) -> i32 {
        // SAFETY: The returned buffer is live and has not yet been prepared.
        unsafe { (self.0.prepare)(descriptor.as_ptr(), direction) }
    }

    fn segment(&mut self, descriptor: Descriptor, offset: u64, options: u32) -> (u64, u64) {
        let mut length = 0;
        // SAFETY: The descriptor is prepared and length is a synchronous output.
        let address =
            unsafe { (self.0.segment)(descriptor.as_ptr(), offset, &mut length, options) };
        (address, length)
    }

    fn mapping(&mut self, descriptor: Descriptor) -> usize {
        // SAFETY: The descriptor owns the mapping through completion and release.
        unsafe { (self.0.mapping)(descriptor.as_ptr()) as usize }
    }

    fn zero(&mut self, pixels: usize, bytes: usize) {
        // SAFETY: The descriptor pins this writable range. The native display
        // owner excludes CPU writers and permits scanout during blanking.
        unsafe { (self.0.zero)(pixels as *mut c_void, bytes) }
    }

    fn barrier(&mut self) {
        // SAFETY: The driver supplies the synchronous ARM store completion barrier.
        unsafe { (self.0.barrier)() }
    }

    fn complete(&mut self, descriptor: Descriptor, direction: u32) {
        // SAFETY: Each prepared descriptor is completed once, before release.
        unsafe { (self.0.complete)(descriptor.as_ptr(), direction) };
    }

    fn release(&mut self, descriptor: Descriptor) {
        // SAFETY: This drops the allocation's single retained reference.
        unsafe { (self.0.release)(descriptor.as_ptr()) }
    }
}

/// # Safety
/// Lend exclusive initialized storage and synchronous, non-throwing IOKit
/// operations. A successful mapping must cover the entire allocation.
// SAFETY: The display driver owns the record through allocation and rollback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_allocate(
    storage: &mut ScanoutStorage,
    ops: &Operations,
    bytes: usize,
    alignment: usize,
) -> bool {
    storage.allocate(&mut Native(ops), bytes, alignment)
}

/// # Safety
/// Stop scanout and lend the sole owner of the prepared descriptor, or empty
/// storage, with the same synchronous, non-throwing operations used to allocate.
// SAFETY: Native retirement transfers the owner's record before release.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_release(storage: &mut ScanoutStorage, ops: &Operations) {
    storage.release(&mut Native(ops));
}

// SAFETY: Some probes precede acquisition of the framebuffer lock. Check a
// by-value snapshot without borrowing or dereferencing the live descriptor.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_fits(storage: ScanoutStorage, bytes: usize) -> bool {
    storage.fits(bytes)
}

/// # Safety
/// Supply the immutable record and synchronous, non-throwing operations.
/// Keep any live mapping writable for its recorded capacity without CPU
/// access from other threads. The display controller may still read it.
// SAFETY: Mode changes serialize use of the reserved framebuffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_clear(
    storage: &ScanoutStorage,
    ops: &Operations,
    bytes: usize,
) {
    storage.clear(&mut Native(ops), bytes);
}
