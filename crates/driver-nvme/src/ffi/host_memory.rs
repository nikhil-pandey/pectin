//! Controller-owned host memory from drivers/storage/nvme/nvme_bcm2712.cpp.
use super::admin::Admin;
use crate::host_memory::{self, Allocator, Offer};
use crate::pages::PAGE_SIZE;
use crate::queue::{Command, Outcome};
use core::ffi::c_void;
use core::mem::offset_of;
use pectin_kernel_iokit::{DeviceDmaRegion, Operations, UncachedDmaRegion};

const PAGE: usize = PAGE_SIZE as usize;
const ENTRIES: usize = PAGE / size_of::<Entry>();

#[repr(C)]
struct Entry {
    address: u64,
    pages: u32,
    reserved: u32,
}

#[repr(C)]
struct HostBuffer {
    list: UncachedDmaRegion,
    chunks: [DeviceDmaRegion; ENTRIES],
    count: u32,
    bytes: u64,
    enabled: bool,
}

#[repr(C)]
struct Memory<'a> {
    buffer: &'a mut HostBuffer,
    ops: &'a Operations,
    clean: unsafe extern "C" fn(*mut c_void, usize),
    publish: unsafe extern "C" fn(),
    admin: &'a Admin,
}

const _: () = {
    assert!(size_of::<Entry>() == 16 && align_of::<Entry>() == 8);
    assert!(offset_of!(Entry, address) == 0 && offset_of!(Entry, pages) == 8);
    assert!(offset_of!(Entry, reserved) == 12 && ENTRIES == 256);
    assert!(size_of::<HostBuffer>() == 6200 && align_of::<HostBuffer>() == 8);
    assert!(offset_of!(HostBuffer, list) == 0 && offset_of!(HostBuffer, chunks) == 32);
    assert!(offset_of!(HostBuffer, count) == 6176 && offset_of!(HostBuffer, bytes) == 6184);
    assert!(offset_of!(HostBuffer, enabled) == 6192);
    assert!(size_of::<Memory>() == 40 && align_of::<Memory>() == 8);
    assert!(offset_of!(Memory, buffer) == 0 && offset_of!(Memory, ops) == 8);
    assert!(offset_of!(Memory, clean) == 16 && offset_of!(Memory, publish) == 24);
    assert!(offset_of!(Memory, admin) == 32);
    assert!(size_of::<Offer>() == 4 && align_of::<Offer>() == 4);
};

impl HostBuffer {
    /// # Safety
    /// The occupied prefix owns prepared, idle descriptors from these operations.
    unsafe fn release_chunks(&mut self, ops: &Operations) {
        for chunk in self.chunks.iter_mut().take(self.count as usize) {
            // SAFETY: Each live chunk is exclusively held and released once.
            unsafe { ops.release_device(chunk) };
        }
    }
}

impl Allocator for Memory<'_> {
    fn list(&mut self) -> u64 {
        let list = &mut self.buffer.list;
        // SAFETY: This empty list belongs to the unpublished initial offer.
        if unsafe { self.ops.allocate_uncached(list, PAGE, PAGE) } {
            list.physical
        } else {
            0
        }
    }

    fn chunk(&mut self, bytes: u64) -> u64 {
        let Some(chunk) = self.buffer.chunks.get_mut(self.buffer.count as usize) else {
            return 0;
        };
        // SAFETY: This unused slot is disjoint from the list. Clean the whole
        // CPU mapping once before giving the physical address to the device.
        if unsafe {
            self.ops
                .allocate_device(chunk, bytes as usize, PAGE, self.clean)
        } {
            chunk.physical
        } else {
            0
        }
    }

    fn record(&mut self, address: u64, pages: u32) {
        let buffer = &mut self.buffer;
        let entries = core::ptr::with_exposed_provenance_mut::<Entry>(buffer.list.address);
        let entry = entries.wrapping_add(buffer.count as usize);
        // SAFETY: Each record follows one successful chunk at the same bounded
        // index. The aligned, write-combined list page is exclusively CPU-owned
        // until the store barrier and Set Features submission.
        unsafe {
            (&raw mut (*entry).address).write_volatile(address);
            (&raw mut (*entry).pages).write_volatile(pages);
            (&raw mut (*entry).reserved).write_volatile(0);
        }
        buffer.bytes = buffer
            .bytes
            .wrapping_add(u64::from(pages) * u64::from(PAGE_SIZE));
        buffer.count = buffer.count.wrapping_add(1);
    }

    fn clear(&mut self) {
        // SAFETY: No chunk in this allocation attempt has been published.
        unsafe { self.buffer.release_chunks(self.ops) };
        self.buffer.count = 0;
        self.buffer.bytes = 0;
    }

    fn publish(&self) {
        // SAFETY: All descriptor writes precede the native store barrier.
        unsafe { (self.publish)() }
    }

    fn submit(&self, command: &mut Command) -> bool {
        self.admin.execute(command, |_| {}) == Outcome::Success
    }
}

/// # Safety
/// Supply an empty native buffer, synchronous non-throwing IOKit operations,
/// a cache cleaner and the serialized admin queue. Keep the buffer disjoint
/// from the queue, callbacks and initialized target word. Retain enabled
/// memory until the controller releases it.
// SAFETY: Registration owns the buffer and the queue until publication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_offer(
    memory: &mut Memory<'_>,
    preferred: u32,
    minimum: u32,
    descriptor_pages: u32,
    descriptors: u16,
    cap: u64,
    target: &mut u64,
) -> Offer {
    let plan = host_memory::plan(preferred, minimum, descriptor_pages, descriptors, cap);
    *target = plan.target;
    host_memory::offer(&plan, memory)
}

/// # Safety
/// Exclusively lend a zeroed or idle host buffer and the same synchronous
/// operations used for allocation. The controller must have no access.
// SAFETY: The native owner only retires an unaccepted or disabled buffer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_release_hmb(buffer: &mut HostBuffer, ops: &Operations) {
    // SAFETY: Complete and release every owned chunk before dropping its list.
    unsafe {
        buffer.release_chunks(ops);
        ops.release_uncached(&mut buffer.list);
    }
    buffer.count = 0;
    buffer.bytes = 0;
    buffer.enabled = false;
}
