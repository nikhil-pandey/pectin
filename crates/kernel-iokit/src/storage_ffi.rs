// SPDX-License-Identifier: MIT
//! Synchronous descriptor operations in native/dma.hpp and native/storage.hpp.
#![allow(unsafe_code, reason = "Darwin IOKit calls and mapped DMA addresses")]

use crate::dma::{Device, Uncached};
use crate::storage::Buffers;
#[cfg(feature = "native")]
use crate::storage::Storage;
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use core::ptr::NonNull;

type Descriptor = NonNull<c_void>;
#[cfg(feature = "native")]
type ScanoutStorage = Storage<Descriptor>;
pub type UncachedDmaRegion = Uncached<Descriptor>;
pub type DeviceDmaRegion = Device<Descriptor>;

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

#[cfg(feature = "native")]
const _: () = {
    assert!(size_of::<ScanoutStorage>() == 32 && align_of::<ScanoutStorage>() == 8);
    assert!(
        offset_of!(ScanoutStorage, descriptor) == 0 && offset_of!(ScanoutStorage, physical) == 8
    );
    assert!(offset_of!(ScanoutStorage, pixels) == 16 && offset_of!(ScanoutStorage, size) == 24);
};

const _: () = {
    assert!(size_of::<UncachedDmaRegion>() == 32 && align_of::<UncachedDmaRegion>() == 8);
    assert!(offset_of!(UncachedDmaRegion, descriptor) == 0);
    assert!(offset_of!(UncachedDmaRegion, physical) == 8);
    assert!(
        offset_of!(UncachedDmaRegion, address) == 16 && offset_of!(UncachedDmaRegion, size) == 24
    );
    assert!(size_of::<DeviceDmaRegion>() == 24 && align_of::<DeviceDmaRegion>() == 8);
    assert!(offset_of!(DeviceDmaRegion, descriptor) == 0);
    assert!(offset_of!(DeviceDmaRegion, physical) == 8 && offset_of!(DeviceDmaRegion, size) == 16);
    assert!(size_of::<Operations>() == 64 && align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, allocate) == 0 && offset_of!(Operations, prepare) == 8);
    assert!(offset_of!(Operations, segment) == 16 && offset_of!(Operations, mapping) == 24);
    assert!(offset_of!(Operations, zero) == 32 && offset_of!(Operations, barrier) == 40);
    assert!(offset_of!(Operations, complete) == 48 && offset_of!(Operations, release) == 56);
};

// Only this module pairs the native callbacks with a storage record.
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

    fn zero(&mut self, address: usize, bytes: usize) {
        // SAFETY: The descriptor pins this writable range. The caller excludes
        // CPU writers and only permits device reads during scanout blanking.
        unsafe { (self.0.zero)(address as *mut c_void, bytes) }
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

#[cfg(feature = "native")]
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

#[cfg(feature = "native")]
/// # Safety
/// Stop scanout and lend the sole owner of the prepared descriptor, or empty
/// storage, with the same synchronous, non-throwing operations used to allocate.
// SAFETY: Native retirement transfers the owner's record before release.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_release(storage: &mut ScanoutStorage, ops: &Operations) {
    storage.release(&mut Native(ops));
}

#[cfg(feature = "native")]
// SAFETY: Some probes precede acquisition of the framebuffer lock. Check a
// by-value snapshot without borrowing or dereferencing the live descriptor.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_fits(storage: ScanoutStorage, bytes: usize) -> bool {
    storage.fits(bytes)
}

#[cfg(feature = "native")]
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

#[cfg(feature = "native")]
/// # Safety
/// Lend an exclusive, initialized region with no active transfers and
/// synchronous non-throwing IOKit operations. A prior descriptor, if any,
/// must be prepared and owned only by this region.
// SAFETY: The native adapter transfers ownership explicitly and replaces
// the region only after its old mapping is idle.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_iokit_uncached_alloc(
    region: &mut UncachedDmaRegion,
    ops: &Operations,
    bytes: usize,
    alignment: usize,
) -> bool {
    // SAFETY: The native owner lends this idle region with its operations.
    unsafe { ops.allocate_uncached(region, bytes, alignment) }
}

#[cfg(feature = "native")]
/// # Safety
/// Stop all transfers and lend the sole owning or empty region with the
/// same synchronous operations used at allocation.
// SAFETY: The native caller relinquishes every alias to the mapping.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_iokit_uncached_release(
    region: &mut UncachedDmaRegion,
    ops: &Operations,
) {
    // SAFETY: The region is idle and the operations match the allocation.
    unsafe { ops.release_uncached(region) };
}

impl Operations {
    /// # Safety
    /// Supply an empty or idle region and synchronous, non-throwing IOKit
    /// operations. A previous descriptor must belong solely to this region.
    /// A successful mapping must cover the rounded allocation.
    pub unsafe fn allocate_uncached(
        &self,
        region: &mut UncachedDmaRegion,
        bytes: usize,
        alignment: usize,
    ) -> bool {
        region.allocate(&mut Native(self), bytes, alignment)
    }

    /// # Safety
    /// Stop all transfers and pass the sole owning or empty region to the
    /// same synchronous operations used at allocation.
    pub unsafe fn release_uncached(&self, region: &mut UncachedDmaRegion) {
        region.release(&mut Native(self));
    }

    /// # Safety
    /// As for uncached allocation. Supply a non-throwing cache operation that
    /// cleans and invalidates the full mapped range before device ownership.
    pub unsafe fn allocate_device(
        &self,
        region: &mut DeviceDmaRegion,
        bytes: usize,
        alignment: usize,
        clean: unsafe extern "C" fn(*mut c_void, usize),
    ) -> bool {
        region.allocate(&mut Native(self), bytes, alignment, |address, length| {
            // SAFETY: The prepared mapping spans the zeroed region. No device
            // has received the physical address yet.
            unsafe { clean(address as *mut c_void, length) }
        })
    }

    /// # Safety
    /// Stop device access before lending the sole owning or empty region.
    /// Supply the same synchronous operations used at allocation.
    pub unsafe fn release_device(&self, region: &mut DeviceDmaRegion) {
        region.release(&mut Native(self));
    }
}
