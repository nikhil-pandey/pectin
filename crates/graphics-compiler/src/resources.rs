//! Render-pass pool choice and client buffer dependencies under the compiler lock.
#![forbid(unsafe_code)]

use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
pub struct Pools {
    allocated: u16,
    compact: u16,
    busy: u16,
}

impl Pools {
    pub fn pick(self, compact: bool, limit: u32) -> Option<u32> {
        let idle = self.allocated & !self.busy;
        let matched = idle & if compact { self.compact } else { !self.compact };
        if matched != 0 {
            return Some(matched.trailing_zeros());
        }
        // Keep room for the next pass. If resizing is necessary the last
        // idle pool is recycled, preserving the native scan order.
        let empty = !self.allocated & !self.busy;
        if empty != 0 && (idle == 0 || self.allocated.count_ones() <= limit) {
            return Some(empty.trailing_zeros());
        }
        if idle != 0 {
            return Some(15 - idle.leading_zeros());
        }
        None
    }
}

// Only the fields used by the render wrapper are visible here. The CPU
// mapping, name and other private mf_bo fields stay opaque.
#[repr(C, align(8))]
pub struct Binding {
    handle: u32,
    offset: u32,
    size: u32,
    mapping: [MaybeUninit<u8>; 12],
    no_sync: bool,
    no_post_sync: bool,
    client: u8,
    shared_read: bool,
    private: [MaybeUninit<u8>; 40],
    surface_id: u32,
}

#[repr(C)]
pub struct Access {
    handle: u32,
    offset: u32,
    surface_id: u32,
    shared_read: bool,
}

impl Access {
    pub fn conflicts(&self, bindings: &[Binding]) -> bool {
        bindings.iter().any(|prior| {
            let alias = self.surface_id != 0 && self.surface_id == prior.surface_id;
            let both_read = self.surface_id == 0
                && self.shared_read
                && prior.shared_read
                && self.offset != 0
                && prior.offset == self.offset;
            (alias || self.handle == prior.handle) && !both_read
        })
    }

    pub fn merge(
        &self,
        bindings: &mut [Binding],
        size: u32,
        no_sync: bool,
        no_post_sync: bool,
    ) -> Option<u32> {
        // Several allocations in a heap can share a handle. Any writable
        // or unclassified binding wins regardless of discovery order.
        let (index, bo) = bindings
            .iter_mut()
            .enumerate()
            .find(|(_, bo)| bo.handle == self.handle && bo.offset == self.offset)?;
        bo.shared_read &= self.shared_read;
        bo.no_sync &= no_sync;
        bo.no_post_sync &= no_post_sync;
        if size != 0 && size != u32::MAX && (bo.size == u32::MAX || size > bo.size) {
            bo.size = size;
        }
        Some(index as u32)
    }
}

const _: () = {
    assert!(size_of::<Pools>() == 6 && align_of::<Pools>() == 2);
    assert!(offset_of!(Pools, allocated) == 0 && offset_of!(Pools, compact) == 2);
    assert!(offset_of!(Pools, busy) == 4);
    assert!(size_of::<Binding>() == 72 && align_of::<Binding>() == 8);
    assert!(offset_of!(Binding, handle) == 0 && offset_of!(Binding, offset) == 4);
    assert!(offset_of!(Binding, size) == 8 && offset_of!(Binding, no_sync) == 24);
    assert!(offset_of!(Binding, no_post_sync) == 25 && offset_of!(Binding, shared_read) == 27);
    assert!(offset_of!(Binding, surface_id) == 68);
    assert!(size_of::<Access>() == 16 && align_of::<Access>() == 4);
    assert!(offset_of!(Access, handle) == 0 && offset_of!(Access, offset) == 4);
    assert!(offset_of!(Access, surface_id) == 8 && offset_of!(Access, shared_read) == 12);
};
