//! Native allocation and publication of the initial Host Memory Buffer.
use super::admin::Admin;
use crate::host_memory::{self, Allocator, Offer};
use crate::queue::{Command, Outcome};
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
struct Memory<'a> {
    context: *mut c_void,
    list: unsafe extern "C" fn(*mut c_void) -> u64,
    chunk: unsafe extern "C" fn(*mut c_void, u64) -> u64,
    record: unsafe extern "C" fn(*mut c_void, u64, u32),
    clear: unsafe extern "C" fn(*mut c_void),
    publish: unsafe extern "C" fn(),
    admin: &'a Admin,
}

const _: () = {
    assert!(size_of::<Memory>() == 56 && align_of::<Memory>() == 8);
    assert!(offset_of!(Memory, context) == 0 && offset_of!(Memory, list) == 8);
    assert!(offset_of!(Memory, chunk) == 16 && offset_of!(Memory, record) == 24);
    assert!(offset_of!(Memory, clear) == 32 && offset_of!(Memory, publish) == 40);
    assert!(offset_of!(Memory, admin) == 48);
    assert!(size_of::<Offer>() == 4 && align_of::<Offer>() == 4);
};

impl Allocator for Memory<'_> {
    fn list(&self) -> u64 {
        // SAFETY: The native owner allocates a single aligned list page.
        unsafe { (self.list)(self.context) }
    }

    fn chunk(&self, bytes: u64) -> u64 {
        // SAFETY: Each request fits the remaining target and uses whole pages.
        // The plan caps the next slot to the list capacity of 256 descriptors.
        unsafe { (self.chunk)(self.context, bytes) }
    }

    fn record(&self, address: u64, pages: u32) {
        // SAFETY: This follows a successful allocation in the same slot. The
        // owner fills one volatile descriptor before advancing its count.
        unsafe { (self.record)(self.context, address, pages) }
    }

    fn clear(&self) {
        // SAFETY: No chunk in this allocation attempt has been published.
        unsafe { (self.clear)(self.context) }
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
/// Supply an empty native buffer, its immutable table of synchronous
/// callbacks and the serialized admin queue. Reserve a list page and space
/// for 256 native chunk records, keep successful allocations live through
/// submission and retain enabled memory until the controller releases it.
/// Lend a separate, initialized target word exclusively for the call.
// SAFETY: Registration owns the buffer and the queue until publication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_offer(
    memory: &Memory<'_>,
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
