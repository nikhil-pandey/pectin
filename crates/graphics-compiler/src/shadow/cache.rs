//! Cache metadata shared by the compute and render paths under the compiler lock.
#![forbid(unsafe_code)]

use super::{Acquisition, Key, LEVELS, MipStore, Removals};
use core::mem::offset_of;

// Match the initialized prefix of shadow_cache_ent in mfcs.c. Its final
// mf_surface and all GPU allocations remain native. Only the dimensions
// of each mf_miptree slice are needed to recognize a raster mip store.
#[repr(C)]
struct Level {
    offset: u32,
    width: u32,
    height: u32,
    stride: u32,
    padded_height: u32,
    tiling: u32,
}

#[repr(C)]
pub(crate) struct Entry {
    key: Key,
    lru_tick: u64,
    surface_id: u32,
    dirty_levels: u32,
    pins: u32,
    valid: bool,
    evicted: bool,
    tree_levels: u32,
    tree_size: u32,
    slices: [Level; LEVELS],
}

const _: () = {
    assert!(size_of::<Level>() == 24 && align_of::<Level>() == 4);
    assert!(offset_of!(Level, width) == 4 && offset_of!(Level, height) == 8);
    assert!(size_of::<Entry>() == 544 && align_of::<Entry>() == 8);
    assert!(offset_of!(Entry, key) == 0 && offset_of!(Entry, lru_tick) == 152);
    assert!(offset_of!(Entry, surface_id) == 160 && offset_of!(Entry, dirty_levels) == 164);
    assert!(offset_of!(Entry, pins) == 168 && offset_of!(Entry, valid) == 172);
    assert!(offset_of!(Entry, evicted) == 173 && offset_of!(Entry, tree_levels) == 176);
    assert!(offset_of!(Entry, tree_size) == 180 && offset_of!(Entry, slices) == 184);
};

pub(crate) fn select(entries: &[Option<&Entry>], view: &Key, render: bool) -> (u32, Acquisition) {
    if view.generation != 0 {
        for (index, entry) in entries.iter().enumerate() {
            let Some(entry) = entry else { continue };
            if entry.valid
                && let Some(dirty) = entry.key.lookup(view, entry.dirty_levels, entry.pins)
                && dirty != u32::MAX
            {
                return (index as u32, Acquisition::plan(view.levels, dirty, render));
            }
        }
    }
    (u32::MAX, Acquisition::plan(view.levels, u32::MAX, render))
}

pub(crate) fn store_mip(
    entries: &mut [Option<&mut Entry>],
    handle: u32,
    root: &Key,
    store: &mut MipStore,
) -> Removals {
    let mut plan = Removals::default();
    for (index, entry) in entries.iter_mut().enumerate() {
        let Some(entry) = entry else { continue };
        if entry.key.handle != handle {
            continue;
        }
        let mut changed = 0;
        if entry.valid {
            for (level, slice) in entry
                .slices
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
            // Native removals compact the list after each eviction.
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
