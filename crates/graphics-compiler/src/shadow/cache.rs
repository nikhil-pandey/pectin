//! Cache metadata shared by the compute and render paths under the compiler lock.
#![forbid(unsafe_code)]

use super::{Acquisition, Key, MipStore, Removals, Slot};
use core::mem::offset_of;
use pectin_graphics_layout::image::Miptree;
use pectin_graphics_layout::transfer::Surface;

// The cache owns a shadow's tiled surface until its last pin is released.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Entry {
    pub(crate) key: Key,
    lru_tick: u64,
    surface_id: u32,
    dirty_levels: u32,
    pins: u32,
    valid: bool,
    evicted: bool,
    pub(crate) tree: Miptree,
    pub(crate) destination: Surface,
}

const _: () = {
    assert!(size_of::<Entry>() == 584 && align_of::<Entry>() == 8);
    assert!(offset_of!(Entry, key) == 0 && offset_of!(Entry, lru_tick) == 152);
    assert!(offset_of!(Entry, surface_id) == 160 && offset_of!(Entry, dirty_levels) == 164);
    assert!(offset_of!(Entry, pins) == 168 && offset_of!(Entry, valid) == 172);
    assert!(offset_of!(Entry, evicted) == 173 && offset_of!(Entry, tree) == 176);
    assert!(offset_of!(Entry, destination) == 544);
};

pub(crate) fn select<'a, Handle>(
    entries: impl Iterator<Item = (Handle, &'a Entry)>,
    view: &Key,
    render: bool,
) -> (Option<Handle>, Acquisition) {
    if view.generation != 0 {
        for (handle, entry) in entries {
            if entry.valid
                && let Some(dirty) = entry.key.lookup(view, entry.dirty_levels, entry.pins)
                && dirty != u32::MAX
            {
                return (Some(handle), Acquisition::plan(view.levels, dirty, render));
            }
        }
    }
    (None, Acquisition::plan(view.levels, u32::MAX, render))
}

pub(crate) fn store_mip<'a>(
    entries: impl Iterator<Item = Option<&'a mut Entry>>,
    handle: u32,
    root: &Key,
    store: &mut MipStore,
) -> Removals {
    let mut plan = Removals::default();
    for (index, entry) in entries.enumerate() {
        let Some(entry) = entry else { continue };
        if entry.key.handle != handle {
            continue;
        }
        let mut changed = 0;
        if entry.valid {
            for (level, slice) in entry
                .tree
                .slice
                .iter()
                .enumerate()
                .take(entry.key.levels as usize)
            {
                store.level_width[level] = slice.width;
                store.level_height[level] = slice.height;
            }
            changed = entry.key.changed_levels(root, store);
        }
        if changed == 0 {
            // Removals compact the list after each eviction.
            plan.push(index - plan.count as usize);
        } else {
            entry.dirty_levels |= changed;
            entry.key.generation = store.next_generation;
        }
    }
    plan
}

#[repr(u8)]
pub(crate) enum Release {
    Keep,
    Remove,
    Recycle,
}

impl Entry {
    #[cfg(native_mip_cache)]
    pub(crate) fn state(&self) -> (u32, bool, u32) {
        (self.surface_id, self.evicted, self.pins)
    }

    pub(crate) fn new(key: Key, surface_id: u32, tree: &Miptree, destination: Surface) -> Self {
        Self {
            key,
            surface_id,
            tree: tree.clone(),
            destination,
            ..Self::default()
        }
    }

    pub(crate) fn slot(&self, bytes: u32) -> Slot {
        Slot {
            lru_tick: self.lru_tick,
            handle: self.key.handle,
            offset: self.key.level_offset[0],
            surface_id: self.surface_id,
            bytes,
            pins: self.pins,
        }
    }

    pub(crate) fn dirty_levels(&self) -> u32 {
        self.dirty_levels
    }

    // A fresh entry starts zeroed. A reused entry is pinned only after
    // wrapping the deferred source or completing the synchronous transfer.
    pub(crate) fn pin(&mut self, clock: &mut u64, plan: &Acquisition) {
        *clock = clock.wrapping_add(1);
        self.lru_tick = *clock;
        self.pins = self.pins.wrapping_add(1);
        self.dirty_levels &= !plan.copy_now;
        self.valid = !plan.deferred;
    }

    pub(crate) fn finish(&mut self, success: bool, remaining: u32) {
        self.valid = success;
        if success {
            self.dirty_levels = remaining;
        }
    }

    // Eviction makes the entry unreachable for new readers. Existing
    // readers still own their pins and recycle the buffer on final release.
    pub(crate) fn detach(&mut self) -> bool {
        self.evicted = true;
        self.pins == 0
    }

    pub(crate) fn unpin(&mut self) -> Release {
        self.pins = self.pins.saturating_sub(1);
        if self.pins != 0 {
            Release::Keep
        } else if self.evicted {
            Release::Recycle
        } else if !self.valid {
            // A deferred copy was abandoned or failed before publication.
            Release::Remove
        } else {
            Release::Keep
        }
    }
}
