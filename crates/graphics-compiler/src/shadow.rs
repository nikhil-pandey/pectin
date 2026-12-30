//! Reuse of transient GPU buffers and cached raster-to-tiled texture copies.
//! Native callers hold the compiler lock and retain all GPU allocations.
#![forbid(unsafe_code)]

pub(crate) mod cache;

use crate::pass::Texture;
use crate::resources::{pass_queues, retirement};
use core::mem::offset_of;
use pectin_graphics_layout::image::{self, Miptree};

pub(crate) const POOL_CAPACITY: usize = 24;
const POOL_BYTES: u64 = 64 << 20;
const LEVELS: usize = image::MAX_LEVELS;
pub const CAPACITY: usize = 64;
const CACHE_BYTES: u64 = 128 << 20;

// Within a job, a texture copy is identified by its base layout and mip
// count. Cross-job cache lookups below also need generation and level offsets.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct JobView {
    pub(crate) handle: u32,
    offset: u32,
    pitch: u32,
    width: u32,
    height: u32,
    format: u32,
    pub(crate) levels: u32,
}

impl JobView {
    pub(crate) fn new(texture: &Texture, format: u32) -> Self {
        Self {
            handle: texture.handle,
            offset: texture.offset,
            pitch: texture.pitch,
            width: texture.width,
            height: texture.height,
            format,
            levels: texture.levels,
        }
    }

    fn find(self, copies: &[Self], check_format: bool) -> Option<usize> {
        copies.iter().position(|copy| {
            copy.handle == self.handle
                && copy.offset == self.offset
                && copy.pitch == self.pitch
                && copy.width == self.width
                && copy.height == self.height
                && (!check_format || copy.format == self.format)
                && copy.levels.max(1) == self.levels.max(1)
        })
    }

    pub(crate) fn lookup(self, copies: &[Self]) -> u32 {
        self.find(copies, true).map_or(u32::MAX, |i| i as u32)
    }

    pub(crate) fn budget(copies: &[Self], units: &[Self]) -> u32 {
        // The pre-split estimate ignores format and counts a missing copy
        // once for every requesting unit, even if two units share a texture.
        units
            .iter()
            .filter(|unit| unit.find(copies, false).is_none())
            .count() as u32
    }
}

const _: () = {
    assert!(size_of::<JobView>() == 28 && align_of::<JobView>() == 4);
    assert!(offset_of!(JobView, handle) == 0 && offset_of!(JobView, offset) == 4);
    assert!(offset_of!(JobView, pitch) == 8 && offset_of!(JobView, width) == 12);
    assert!(offset_of!(JobView, height) == 16 && offset_of!(JobView, format) == 20);
    assert!(offset_of!(JobView, levels) == 24);
};

#[repr(C)]
#[derive(Default)]
pub struct BufferPool {
    pub(crate) size: [u32; POOL_CAPACITY],
    pub(crate) count: u32,
    pub(crate) mapped: u32,
}

impl BufferPool {
    fn sizes(&self) -> &[u32] {
        &self.size[..(self.count as usize).min(POOL_CAPACITY)]
    }

    pub fn take(&self, bytes: u32, mapped: bool) -> Option<u32> {
        // Keep GPU-only buffers unmapped. Prefer the first exact match and
        // reject large buffers that would waste more than half their capacity.
        let mut best = None;
        let mut best_size = u32::MAX;
        for (i, &size) in self.sizes().iter().enumerate() {
            if size < bytes || (self.mapped & (1 << i) != 0) != mapped {
                continue;
            }
            if size > bytes.wrapping_mul(2) && size > 256 << 10 {
                continue;
            }
            if size < best_size {
                best = Some(i as u32);
                best_size = size;
                if size == bytes {
                    break;
                }
            }
        }
        best
    }

    pub fn give(&self, bytes: u32) -> Option<u32> {
        if u64::from(bytes) > POOL_BYTES / 2 {
            return None;
        }
        let sizes = self.sizes();
        let mut total = u64::from(bytes) + sizes.iter().copied().map(u64::from).sum::<u64>();
        for (i, &size) in sizes.iter().enumerate() {
            if sizes.len() - i < POOL_CAPACITY && total <= POOL_BYTES {
                return Some(i as u32);
            }
            total -= u64::from(size);
        }
        Some(sizes.len() as u32)
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Key {
    generation: u64,
    handle: u32,
    width: u32,
    height: u32,
    format: u32,
    levels: u32,
    level_offset: [u32; LEVELS],
    level_pitch: [u32; LEVELS],
}

#[repr(C)]
pub struct MipStore {
    next_generation: u64,
    offset: u32,
    stride: u32,
    width: u32,
    height: u32,
    layers: u32,
    is_2d: u32,
    raster: u32,
    level_width: [u32; LEVELS],
    level_height: [u32; LEVELS],
}

pub fn dirty_for_view(dirty: u32, levels: u32) -> u32 {
    if levels == 1 { dirty & 1 } else { dirty }
}

impl Key {
    pub(crate) fn new(texture: &Texture, format: u32) -> Self {
        let levels = texture.levels.max(1);
        let mut level_offset = [0; LEVELS];
        let mut level_pitch = [0; LEVELS];
        // The base image comes from the view even when it belongs to a
        // larger chain. Reject oversized chains during layout, after lookup.
        level_offset[0] = texture.offset;
        level_pitch[0] = texture.pitch;
        let count = levels as usize;
        if count <= LEVELS {
            level_offset[1..count].copy_from_slice(&texture.level_offset[1..count]);
            level_pitch[1..count].copy_from_slice(&texture.level_pitch[1..count]);
        }
        Self {
            generation: texture.generation,
            handle: texture.handle,
            width: texture.width,
            height: texture.height,
            format,
            levels,
            level_offset,
            level_pitch,
        }
    }

    fn matches(&self, view: &Self) -> bool {
        let levels = view.levels as usize;
        // A level-zero view can share a full tiled chain. A chain requires
        // every raster offset and pitch, including level zero, to agree.
        (1..=LEVELS).contains(&levels)
            && (levels == 1 || self.levels == view.levels)
            && self.generation == view.generation
            && self.handle == view.handle
            && self.width == view.width
            && self.height == view.height
            && self.format == view.format
            && self.level_offset[..levels] == view.level_offset[..levels]
            && self.level_pitch[..levels] == view.level_pitch[..levels]
    }

    pub fn lookup(&self, view: &Self, dirty: u32, pins: u32) -> Option<u32> {
        let refresh = dirty_for_view(dirty, view.levels);
        // Never modify a copy held by another reader.
        (view.generation != 0 && self.matches(view) && (refresh == 0 || pins == 0))
            .then_some(refresh)
    }

    pub fn changed_levels(&self, root: &Self, store: &MipStore) -> u32 {
        if root.generation == 0
            || store.next_generation == 0
            || root.generation == store.next_generation
            || store.is_2d == 0
            || store.layers > 1
            || root.levels <= 1
            || store.raster == 0
            || !self.matches(root)
        {
            return 0;
        }
        let mut changed = 0;
        for level in 0..root.levels as usize {
            if self.level_offset[level] == store.offset
                && self.level_pitch[level] == store.stride
                && store.level_width[level] == store.width
                && store.level_height[level] == store.height
            {
                changed |= 1 << level;
            }
        }
        changed
    }
}

#[repr(u8)]
#[derive(PartialEq)]
enum Layout {
    Cached,
    Single,
    Chain,
    Invalid,
}

#[repr(C)]
pub(crate) struct Acquisition {
    copy_now: u32,
    layout: Layout,
    deferred: bool,
    pub(crate) hit: bool,
}

#[repr(u8)]
pub(crate) enum AcquireStatus {
    Ready,
    Reused,
    LayoutError,
    BindError,
    MemoryError,
    FillError,
}

// Measure the actual pooled buffer against the cache after eviction.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Allocation {
    used: u64,
    count: u32,
    pub(crate) bytes: u32,
}

pub(crate) trait Storage {
    fn wrap(&mut self) -> bool;
    fn slots(&self, slots: &mut [Slot; CAPACITY]);
    fn remove(&mut self, removals: Removals);
    fn allocate(&mut self, need: u32, tree: Option<&Miptree>) -> Option<Allocation>;
    fn fill(&mut self, mask: u32) -> bool;
    fn recycle(&mut self);
    fn create_entry(&mut self);
    fn entry(&mut self) -> Option<&mut cache::Entry>;
}

impl Acquisition {
    pub(crate) fn plan(levels: u32, dirty: u32, render: bool) -> Self {
        // Lookup returns the view's dirty mask, or all ones for a miss.
        // Compute refreshes synchronously and counts a successful refresh
        // as a hit. Render reserves the source first, then counts a miss
        // and leaves the cache entry invalid until the deferred copy runs.
        let cached = dirty != u32::MAX;
        let layout = if cached {
            Layout::Cached
        } else if levels > LEVELS as u32 {
            Layout::Invalid
        } else if levels > 1 {
            Layout::Chain
        } else {
            Layout::Single
        };
        let deferred = render && dirty != 0;
        Self {
            copy_now: if render { 0 } else { dirty },
            layout,
            deferred,
            hit: cached && !deferred,
        }
    }

    pub(crate) fn execute(
        &self,
        key: &Key,
        count: usize,
        clock: &mut u64,
        storage: &mut impl Storage,
    ) -> AcquireStatus {
        use AcquireStatus::*;

        if self.layout == Layout::Cached {
            if self.deferred && !storage.wrap() {
                return BindError;
            }
            if self.copy_now != 0 && !storage.fill(self.copy_now) {
                if let Some(entry) = storage.entry() {
                    entry.finish(false, 0);
                }
                return FillError;
            }
            if let Some(entry) = storage.entry() {
                entry.pin(clock, self);
            }
            return Reused;
        }

        let tree = match self.layout {
            Layout::Invalid => return LayoutError,
            Layout::Chain => {
                let Some(tree) = Miptree::layout(key.width, key.height, key.format, key.levels)
                else {
                    return LayoutError;
                };
                Some(tree)
            }
            _ => None,
        };

        // A failed wrap on a miss still evicts before reporting the
        // allocation failure. Single-level sizing also follows the wrap.
        let wrapped = !self.deferred || storage.wrap();
        let need = match &tree {
            Some(tree) => tree.size,
            None => image::uif_size(key.width, key.height, key.format),
        };
        let prepare = cacheable(key.generation, need);
        if prepare {
            let mut slots = [Slot::default(); CAPACITY];
            storage.slots(&mut slots);
            storage.remove(evict(
                &mut slots[..count],
                need,
                key.handle,
                key.level_offset[0],
            ));
        }
        if !wrapped {
            return MemoryError;
        }
        let Some(allocation) = storage.allocate(need, tree.as_ref()) else {
            return MemoryError;
        };
        if self.copy_now != 0 && !storage.fill(self.copy_now) {
            storage.recycle();
            return FillError;
        }
        if prepare && fits(allocation.count, allocation.used, allocation.bytes) {
            // If entry allocation fails the caller keeps the uncached BO.
            storage.create_entry();
            if let Some(entry) = storage.entry() {
                entry.pin(clock, self);
            }
        }
        Ready
    }
}

const _: () = {
    assert!(size_of::<Allocation>() == 16 && align_of::<Allocation>() == 8);
    assert!(offset_of!(Allocation, used) == 0 && offset_of!(Allocation, count) == 8);
    assert!(offset_of!(Allocation, bytes) == 12);
    assert!(Layout::Cached as u8 == 0 && Layout::Single as u8 == 1);
    assert!(Layout::Chain as u8 == 2 && Layout::Invalid as u8 == 3);
    assert!(size_of::<Acquisition>() == 8 && align_of::<Acquisition>() == 4);
    assert!(offset_of!(Acquisition, copy_now) == 0 && offset_of!(Acquisition, layout) == 4);
    assert!(offset_of!(Acquisition, deferred) == 5 && offset_of!(Acquisition, hit) == 6);
};

pub fn cacheable(generation: u64, need: u32) -> bool {
    generation != 0 && u64::from(need) <= CACHE_BYTES / 2
}

pub fn fits(count: u32, used: u64, bytes: u32) -> bool {
    (count as usize) < CAPACITY && used.saturating_add(u64::from(bytes)) <= CACHE_BYTES
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Slot {
    lru_tick: u64,
    handle: u32,
    offset: u32,
    surface_id: u32,
    bytes: u32,
    pins: u32,
}

#[repr(C)]
pub struct Removals {
    count: u32,
    index: [u8; CAPACITY],
}

impl Default for Removals {
    fn default() -> Self {
        Self {
            count: 0,
            index: [0; CAPACITY],
        }
    }
}

impl Removals {
    pub(crate) fn indices(&self) -> &[u8] {
        &self.index[..self.count as usize]
    }

    fn push(&mut self, index: usize) {
        self.index[self.count as usize] = index as u8;
        self.count += 1;
    }

    fn remove(&mut self, slots: &mut [Slot], index: usize) {
        self.push(index);
        slots.copy_within(index + 1.., index);
    }
}

fn remove_matching(slots: &mut [Slot], matches: impl Fn(&Slot) -> bool) -> Removals {
    let mut plan = Removals::default();
    let mut i = 0;
    let mut count = slots.len();
    while i < count {
        if matches(&slots[i]) {
            plan.remove(&mut slots[..count], i);
            count -= 1;
        } else {
            i += 1;
        }
    }
    plan
}

pub fn invalidate(slots: &mut [Slot], handle: u32, surface_id: u32) -> Removals {
    remove_matching(slots, |slot| {
        (handle != 0 || surface_id != 0)
            && (slot.handle == handle || (surface_id != 0 && slot.surface_id == surface_id))
    })
}

pub fn evict(slots: &mut [Slot], need: u32, handle: u32, offset: u32) -> Removals {
    // Preserve release order: the returned BOs enter a FIFO pool.
    let mut plan = remove_matching(slots, |slot| {
        slot.pins == 0 && slot.handle == handle && slot.offset == offset
    });
    let mut count = slots.len() - plan.count as usize;
    let mut used = slots[..count].iter().map(|s| u64::from(s.bytes)).sum();
    while count > 0 && !fits(count as u32, used, need) {
        let victim = slots[..count]
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.pins == 0 && slot.lru_tick < u64::MAX)
            .min_by_key(|(_, slot)| slot.lru_tick);
        let Some((index, slot)) = victim else {
            break;
        };
        used -= u64::from(slot.bytes);
        plan.remove(&mut slots[..count], index);
        count -= 1;
    }
    plan
}

// Match graphics/compiler/mfcs_shadow.h on both host architectures.
const _: () = {
    assert!(size_of::<BufferPool>() == 104 && align_of::<BufferPool>() == 4);
    assert!(offset_of!(BufferPool, size) == 0 && offset_of!(BufferPool, count) == 96);
    assert!(offset_of!(BufferPool, mapped) == 100);
    assert!(size_of::<Key>() == 152 && align_of::<Key>() == 8);
    assert!(offset_of!(Key, generation) == 0 && offset_of!(Key, handle) == 8);
    assert!(offset_of!(Key, width) == 12 && offset_of!(Key, height) == 16);
    assert!(offset_of!(Key, format) == 20 && offset_of!(Key, levels) == 24);
    assert!(offset_of!(Key, level_offset) == 28 && offset_of!(Key, level_pitch) == 88);
    assert!(size_of::<MipStore>() == 160 && align_of::<MipStore>() == 8);
    assert!(offset_of!(MipStore, next_generation) == 0 && offset_of!(MipStore, offset) == 8);
    assert!(offset_of!(MipStore, stride) == 12 && offset_of!(MipStore, width) == 16);
    assert!(offset_of!(MipStore, height) == 20 && offset_of!(MipStore, layers) == 24);
    assert!(offset_of!(MipStore, is_2d) == 28 && offset_of!(MipStore, raster) == 32);
    assert!(offset_of!(MipStore, level_width) == 36 && offset_of!(MipStore, level_height) == 96);
    assert!(size_of::<Slot>() == 32 && align_of::<Slot>() == 8);
    assert!(offset_of!(Slot, lru_tick) == 0 && offset_of!(Slot, handle) == 8);
    assert!(offset_of!(Slot, offset) == 12 && offset_of!(Slot, surface_id) == 16);
    assert!(offset_of!(Slot, bytes) == 20 && offset_of!(Slot, pins) == 24);
    assert!(size_of::<Removals>() == 68 && align_of::<Removals>() == 4);
    assert!(offset_of!(Removals, count) == 0 && offset_of!(Removals, index) == 4);
};

// A mip chain shares one source sync, even when no dirty level is
// selected. For a standalone surface the backend handles synchronization
// and the copy always includes level zero, irrespective of the mask.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Transfers {
    levels: [u8; LEVELS],
    count: u8,
    chain: bool,
    sync: bool,
}

impl Transfers {
    pub(crate) fn execute(
        &self,
        sync: impl FnOnce() -> bool,
        mut submit: impl FnMut(u32, bool) -> bool,
    ) -> bool {
        (!self.sync || sync())
            && self.levels[..self.count as usize]
                .iter()
                .all(|&level| submit(u32::from(level), self.chain))
    }

    pub(crate) fn plan(levels: u32, mask: u32, no_sync: bool) -> Self {
        let mut result = Self::default();
        if levels <= 1 {
            result.count = 1;
            return result;
        }
        assert!(levels <= LEVELS as u32);
        result.chain = true;
        result.sync = !no_sync;
        for level in 0..levels {
            if mask & (1 << level) != 0 {
                result.levels[result.count as usize] = level as u8;
                result.count += 1;
            }
        }
        result
    }
}

#[repr(C)]
pub(crate) struct CopyMode {
    queued: bool,
    wait: bool,
}

impl CopyMode {
    pub(crate) fn new(queue: bool, destination_clean: bool, source_clean: bool) -> Self {
        let queued = queue && destination_clean;
        Self {
            queued,
            wait: !queued || !source_clean,
        }
    }
}

const _: () = {
    assert!(size_of::<Transfers>() == 18 && align_of::<Transfers>() == 1);
    assert!(offset_of!(Transfers, levels) == 0 && offset_of!(Transfers, count) == 15);
    assert!(offset_of!(Transfers, chain) == 16 && offset_of!(Transfers, sync) == 17);
    assert!(size_of::<CopyMode>() == 2 && align_of::<CopyMode>() == 1);
    assert!(offset_of!(CopyMode, queued) == 0 && offset_of!(CopyMode, wait) == 1);
};

#[repr(C)]
pub(crate) struct CopyState {
    destination: u32,
    pending: u32,
    levels: u32,
    ticket: bool,
    queued_compute: bool,
    destination_clean: bool,
    source_clean: bool,
}

const _: () = {
    assert!(size_of::<CopyState>() == 16 && align_of::<CopyState>() == 4);
    assert!(offset_of!(CopyState, destination) == 0 && offset_of!(CopyState, pending) == 4);
    assert!(offset_of!(CopyState, levels) == 8 && offset_of!(CopyState, ticket) == 12);
    assert!(offset_of!(CopyState, queued_compute) == 13);
    assert!(
        offset_of!(CopyState, destination_clean) == 14 && offset_of!(CopyState, source_clean) == 15
    );
};

impl CopyState {
    // Return the remaining dirty levels only after the transfer succeeds.
    pub(crate) fn execute<Reader: Copy>(
        self,
        mut reader: impl FnMut(u32) -> (Reader, u32),
        mut destination: impl FnMut(Reader, u32) -> u32,
        mut retire_step: impl FnMut(Reader, retirement::Step, u64) -> u64,
        wait: impl FnOnce(),
        dirty_levels: impl FnOnce() -> u32,
        fill: impl FnOnce(bool, u32) -> bool,
    ) -> Option<u32> {
        // A shared job must sample the old copy before we refill it. Check
        // each receipt in turn because submitting one can submit others.
        for index in 0..self.pending {
            let (prior, views) = reader(index);
            if (0..views).any(|slot| destination(prior, slot) == self.destination) {
                retirement::receipt(|step, value| retire_step(prior, step, value));
            }
        }

        let mode = CopyMode::new(
            pass_queues(self.ticket, self.queued_compute),
            self.destination_clean,
            self.source_clean,
        );
        if mode.wait {
            wait();
        }

        // A wait can retire older passes. Read the pinned entry afterwards.
        // A new copy has no dirty bits yet and needs every level filled.
        let dirty = dirty_levels();
        let refresh = dirty_for_view(dirty, self.levels);
        let mask = if refresh == 0 { u32::MAX } else { refresh };
        fill(mode.queued, mask).then_some(dirty & !refresh)
    }
}
