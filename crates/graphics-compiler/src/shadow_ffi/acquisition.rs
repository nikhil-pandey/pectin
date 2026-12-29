//! Locked texture acquisition. Native code owns the GPU buffers and publishes
//! a new entry into its table only after Rust pins it.

use crate::pass::Texture;
use crate::shadow::cache::{self, Entry};
use crate::shadow::{
    AcquireStatus, Acquisition, Allocation, CAPACITY, Key, Removals, Slot, Storage,
};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_layout::image::Miptree;

#[repr(C)]
struct Ops {
    wrap: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    slots: unsafe extern "C" fn(*mut Slot),
    remove: unsafe extern "C" fn(Removals),
    allocate: unsafe extern "C" fn(*mut c_void, u32, Option<&Miptree>, *mut Allocation) -> bool,
    fill: unsafe extern "C" fn(*mut c_void, *const Entry, u32, u32) -> bool,
    recycle: unsafe extern "C" fn(*mut c_void),
    create_entry: unsafe extern "C" fn(*mut c_void) -> *mut Entry,
}

#[repr(C)]
struct Selection {
    key: Key,
    entry: *mut Entry,
    plan: Acquisition,
}

#[repr(C)]
struct Reservation {
    entry: *mut Entry,
    status: AcquireStatus,
}

const _: () = {
    assert!(size_of::<Ops>() == 56 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, wrap) == 0 && offset_of!(Ops, slots) == 8);
    assert!(offset_of!(Ops, remove) == 16 && offset_of!(Ops, allocate) == 24);
    assert!(offset_of!(Ops, fill) == 32 && offset_of!(Ops, recycle) == 40);
    assert!(offset_of!(Ops, create_entry) == 48);
    assert!(size_of::<Selection>() == 168 && align_of::<Selection>() == 8);
    assert!(offset_of!(Selection, key) == 0 && offset_of!(Selection, entry) == 152);
    assert!(offset_of!(Selection, plan) == 160);
    assert!(size_of::<Reservation>() == 16 && align_of::<Reservation>() == 8);
    assert!(offset_of!(Reservation, entry) == 0 && offset_of!(Reservation, status) == 8);
};

// Confined to one acquisition under g_lock. The selected entry survives
// every callback. Evictions only happen on a miss, before create_entry.
struct Native<'a> {
    context: *mut c_void,
    ops: &'a Ops,
    texture: &'a Texture,
    entry: *mut Entry,
}

impl Storage for Native<'_> {
    fn wrap(&mut self) -> bool {
        // SAFETY: Deferred requests retain the pass and source binding.
        unsafe { (self.ops.wrap)(self.context, self.texture.source_span()) }
    }

    fn slots(&self, slots: &mut [Slot; CAPACITY]) {
        // SAFETY: The locked table fits the exclusive scratch array.
        unsafe { (self.ops.slots)(slots.as_mut_ptr()) }
    }

    fn remove(&mut self, removals: Removals) {
        // SAFETY: Indices describe the same locked table in removal order.
        // No borrow from selection or slot collection is still live.
        unsafe { (self.ops.remove)(removals) }
    }

    fn allocate(&mut self, need: u32, tree: Option<&Miptree>) -> Option<Allocation> {
        let mut allocation = Allocation::default();
        // SAFETY: The job owns the destination and copies the borrowed layout.
        // The callback fills the disjoint output on success.
        unsafe { (self.ops.allocate)(self.context, need, tree, &mut allocation) }
            .then_some(allocation)
    }

    fn fill(&mut self, mask: u32) -> bool {
        // SAFETY: Either a retained entry or the newly allocated destination
        // supplies the surface. No borrow of cache metadata overlaps the fill.
        unsafe { (self.ops.fill)(self.context, self.entry, mask, self.texture.source_span()) }
    }

    fn recycle(&mut self) {
        // SAFETY: A failed new fill leaves the destination owned by this job.
        unsafe { (self.ops.recycle)(self.context) }
    }

    fn create_entry(&mut self) {
        // SAFETY: The job owns a complete destination. Native code returns
        // null or a fresh initialized entry, unpublished until we return.
        self.entry = unsafe { (self.ops.create_entry)(self.context) };
    }

    fn entry(&mut self) -> Option<&mut Entry> {
        // SAFETY: The lock excludes other users of this live entry. Borrowing
        // self exclusively prevents a callback until the metadata borrow ends.
        unsafe { self.entry.as_mut() }
    }
}

/// # Safety
/// Hold the compiler lock and lend the immutable texture and table.
/// The active prefix contains initialized, aligned, live entry pointers.
/// Keep the lock and all entries until the matching reservation.
// SAFETY: Sole implementation of pectin_shadow_select in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_select(
    entries: &[*mut Entry; CAPACITY],
    count: u32,
    texture: &Texture,
    format: u32,
    render: bool,
) -> Selection {
    let key = Key::new(texture, format);
    let active = entries[..(count as usize).min(CAPACITY)]
        .iter()
        .copied()
        .filter_map(|entry| {
            // SAFETY: Only the locked, initialized prefix is inspected.
            unsafe { entry.as_ref() }.map(|metadata| (entry, metadata))
        });
    let (selected, plan) = cache::select(active, &key, render);
    Selection {
        key,
        entry: selected.unwrap_or(ptr::null_mut()),
        plan,
    }
}

/// # Safety
/// Under the same compiler lock, lend the unchanged selection, texture and cache
/// count, exclusive clock and immutable operations, all disjoint from the
/// table and entries. The synchronous, non-unwinding callbacks follow
/// mfcs_shadow.h and retain the context, source binding and selected entry.
// SAFETY: Sole implementation of pectin_shadow_reserve in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_shadow_reserve(
    selection: &Selection,
    texture: &Texture,
    count: u32,
    clock: &mut u64,
    context: *mut c_void,
    ops: &Ops,
) -> Reservation {
    let mut storage = Native {
        context,
        ops,
        texture,
        entry: selection.entry,
    };
    let status = selection.plan.execute(
        &selection.key,
        (count as usize).min(CAPACITY),
        clock,
        &mut storage,
    );
    Reservation {
        entry: storage.entry,
        status,
    }
}
