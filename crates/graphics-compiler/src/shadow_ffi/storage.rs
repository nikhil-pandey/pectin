//! Buffer reuse, shadow lifetime and pass destruction under the compiler
//! lock. Native storage remains valid until the corresponding release.
//! No table or entry borrow spans a device operation.

use crate::pass::{COUNTERS, MAX_COUNTERS, Texture};
use crate::pass_ffi::wrappers::Wrappers;
use crate::shadow::cache::{self, Entry, Release};
use crate::shadow::{self, BufferPool, CAPACITY, Key, MipStore, POOL_CAPACITY, Removals, Slot};
use core::ffi::{CStr, c_void};
use core::mem::offset_of;
use core::ptr::{self, NonNull};
use pectin_graphics_layout::transfer::Buffer as Bo;
use pectin_graphics_v3d::compiler as v3d;

type Buffer = *mut c_void;

#[repr(C)]
pub(crate) struct Ops {
    entries: *mut [*mut Entry; CAPACITY],
    count: *mut u32,
    bytes: *mut u64,
    pool: *mut [Buffer; POOL_CAPACITY],
    pooled: *mut u32,
    ready: *const bool,
    device: *mut c_void,
    free: unsafe extern "C" fn(*mut c_void),
}

#[repr(C)]
pub(crate) struct Mip {
    store: MipStore,
    root: *const Texture,
    format: u32,
    handle: u32,
}

#[repr(C)]
pub(crate) struct Invalidation {
    pub(crate) handle: u32,
    pub(crate) sid: u32,
}

#[repr(C)]
pub(crate) struct Hold {
    entry: *mut *mut Entry,
    buffer: *mut Buffer,
}

const _: () = {
    assert!(size_of::<Ops>() == 64 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, entries) == 0 && offset_of!(Ops, count) == 8);
    assert!(offset_of!(Ops, bytes) == 16 && offset_of!(Ops, pool) == 24);
    assert!(offset_of!(Ops, pooled) == 32 && offset_of!(Ops, ready) == 40);
    assert!(offset_of!(Ops, device) == 48 && offset_of!(Ops, free) == 56);
    assert!(size_of::<Mip>() == 176 && align_of::<Mip>() == 8);
    assert!(offset_of!(Mip, store) == 0 && offset_of!(Mip, root) == 160);
    assert!(offset_of!(Mip, format) == 168 && offset_of!(Mip, handle) == 172);
    assert!(size_of::<Invalidation>() == 8 && offset_of!(Invalidation, sid) == 4);
    assert!(size_of::<Hold>() == 16 && offset_of!(Hold, buffer) == 8);
};

#[derive(Clone, Copy)]
pub(crate) struct Cache<'a>(&'a Ops);

impl<'a> Cache<'a> {
    /// # Safety
    /// Hold the compiler lock throughout use. The disjoint, initialized
    /// native tables, counters and device operations must satisfy the
    /// lifetime and ownership rules of mfcs_shadow.h.
    pub(crate) unsafe fn locked(ops: &'a Ops) -> Self {
        Self(ops)
    }

    fn count(self) -> usize {
        // SAFETY: Only this controller changes the active prefix.
        unsafe { *self.0.count as usize }
    }

    pub(super) fn select(
        self,
        key: &Key,
        render: bool,
    ) -> (*mut Entry, shadow::Acquisition, usize) {
        let count = self.count().min(CAPACITY);
        // SAFETY: The locked table contains live metadata in its active
        // prefix. Its borrow ends before a miss can evict any entry.
        let entries = unsafe { &*self.0.entries }[..count]
            .iter()
            .filter_map(|&ptr| {
                // SAFETY: Each selected pointer remains live under the lock.
                unsafe { ptr.as_ref() }.map(|entry| (ptr, entry))
            });
        let (entry, plan) = cache::select(entries, key, render);
        (entry.unwrap_or(ptr::null_mut()), plan, count)
    }

    /// # Safety
    /// Publish a fresh pinned entry whose allocation fits the current table
    /// and byte budget. No other operation may change either before insertion.
    pub(super) unsafe fn publish(self, entry: *mut Entry, bytes: u32) {
        let count = self.count();
        // SAFETY: The reservation checked both limits after any evictions.
        unsafe {
            (*self.0.entries)[count] = entry;
            *self.0.count += 1;
            *self.0.bytes += u64::from(bytes);
        }
    }

    fn snapshot(self) -> BufferPool {
        // SAFETY: The compiler lock protects the initialized prefix and
        // all of its retained device allocations.
        unsafe {
            let mut pool = BufferPool {
                count: *self.0.pooled,
                ..BufferPool::default()
            };
            for (i, size) in pool.size[..pool.count as usize].iter_mut().enumerate() {
                let bo = (*self.0.pool)[i].cast::<Bo>();
                *size = (*bo).size;
                if !(*bo).map.is_null() {
                    pool.mapped |= 1 << i;
                }
            }
            pool
        }
    }

    fn remove_buffer(self, index: usize) -> Buffer {
        // SAFETY: Only the locked owner may compact the active prefix.
        // Relinquish its last slot before any backend release can run.
        unsafe {
            let pool = &mut *self.0.pool;
            let count = *self.0.pooled as usize;
            let buffer = pool[index];
            pool.copy_within(index + 1..count, index);
            pool[count - 1] = ptr::null_mut();
            *self.0.pooled -= 1;
            buffer
        }
    }

    pub(crate) fn acquire(self, bytes: u32, mapped: bool, tag: &CStr) -> Option<NonNull<Bo>> {
        let Some(index) = self.snapshot().take(bytes, mapped) else {
            // SAFETY: The locked device owns the backend. No table borrow
            // extends over a new allocation or the synchronous tag copy.
            return NonNull::new(unsafe {
                v3d::create_buffer(self.0.device, bytes, tag, mapped).cast()
            });
        };
        let buffer = self.remove_buffer(index as usize).cast::<Bo>();
        // SAFETY: The selected buffer is no longer pooled or in flight.
        // Discard the former upload prefix before the next user sees it.
        unsafe { (*buffer).upload_bytes = 0 };
        NonNull::new(buffer)
    }

    pub(super) fn shadow(self, bytes: u32) -> Option<(*mut Bo, shadow::Allocation)> {
        let bo = self.acquire(bytes, false, c"mfrp_tex")?.as_ptr();
        // SAFETY: The cache is locked and the new allocation belongs to
        // this request. Reuse may supply a larger BO than requested.
        let allocation = unsafe {
            shadow::Allocation {
                used: *self.0.bytes,
                count: *self.0.count,
                bytes: (*bo).size,
            }
        };
        Some((bo, allocation))
    }

    /// # Safety
    /// Transfer ownership of one live, unpooled buffer or supply null.
    pub(super) unsafe fn give(self, buffer: Buffer) {
        if buffer.is_null() {
            return;
        }
        // SAFETY: Inspect the initialized pool and the transferred buffer.
        let (pool, bytes) = unsafe { (self.snapshot(), (*buffer.cast::<Bo>()).size) };
        let Some(evict) = pool.give(bytes) else {
            // SAFETY: The buffer exceeds the reuse limit and is unowned.
            unsafe { v3d::destroy_buffer(self.0.device, buffer) };
            return;
        };
        for _ in 0..evict {
            // SAFETY: The plan removes a live prefix in FIFO order.
            unsafe { v3d::destroy_buffer(self.0.device, self.remove_buffer(0)) };
        }
        // SAFETY: The plan reserves one slot at the end of the live prefix.
        unsafe {
            (*self.0.pool)[*self.0.pooled as usize] = buffer;
            *self.0.pooled += 1;
        }
    }

    pub(super) fn slots(self, slots: &mut [Slot; CAPACITY]) {
        for (i, slot) in slots[..self.count()].iter_mut().enumerate() {
            // SAFETY: Every published entry owns a live destination BO.
            // No removal or device operation runs during this snapshot.
            unsafe {
                let entry = &*(*self.0.entries)[i];
                *slot = entry.slot((*entry.destination.bo).size);
            }
        }
    }

    /// # Safety
    /// The entry is detached and has no remaining pins.
    unsafe fn recycle(self, entry: *mut Entry) {
        // SAFETY: The buffer outlives its final use. Release it before
        // freeing the allocation holding the native surface.
        unsafe {
            self.give((*entry).destination.bo.cast());
            (self.0.free)(entry.cast());
        }
    }

    fn remove_at(self, index: usize) {
        let count = self.count();
        assert!(index < count);
        // SAFETY: The index belongs to the current locked prefix. No
        // reference to the entry or table overlaps the native projections.
        let entry = unsafe { (*self.0.entries)[index] };
        // SAFETY: The active entry owns its native surface and optional BO.
        let buffer = unsafe { (*entry).destination.bo };
        if !buffer.is_null() {
            // SAFETY: The current entry remains counted until compaction.
            let bytes = unsafe { (*buffer).size };
            // SAFETY: The byte total is exclusive under the lock.
            unsafe { *self.0.bytes = (*self.0.bytes).wrapping_sub(u64::from(bytes)) };
        }
        // SAFETY: The exclusive table holds count distinct live entries.
        // A detached entry stays alive until its final reader releases it.
        unsafe {
            let entries = &mut *self.0.entries;
            entries.copy_within(index + 1..count, index);
            entries[count - 1] = ptr::null_mut();
            *self.0.count -= 1;
            if (*entry).detach() {
                self.recycle(entry);
            }
        }
    }

    pub(super) fn remove(self, plan: Removals) {
        for &index in plan.indices() {
            self.remove_at(index as usize);
        }
    }

    pub(crate) fn invalidate(self, handle: u32, sid: u32) {
        let mut slots = [Slot::default(); CAPACITY];
        self.slots(&mut slots);
        self.remove(shadow::invalidate(&mut slots[..self.count()], handle, sid));
    }

    /// # Safety
    /// A non-null root describes a live, initialized, immutable texture
    /// disjoint from the cache for this call.
    pub(crate) unsafe fn store_mip(self, mut mip: Mip) {
        // SAFETY: Read only the retained root, if present.
        let key = unsafe { mip.root.as_ref() }
            .map(|root| Key::new(root, mip.format))
            .unwrap_or_default();
        // SAFETY: Each active pointer identifies distinct, aligned metadata.
        // Pinned readers cannot access it under the lock. The iterator and
        // its borrows expire before removal can compact or free entries.
        let entries = unsafe { &*self.0.entries }[..self.count()]
            .iter()
            .map(|&entry| {
                // SAFETY: The live prefix is exclusive for this iteration.
                unsafe { entry.as_mut() }
            });
        let plan = cache::store_mip(entries, mip.handle, &key, &mut mip.store);
        self.remove(plan);
    }

    /// # Safety
    /// The slot exclusively lends its entry pointer and, if uncached, its
    /// owned buffer pointer. Both fields survive any eviction.
    pub(crate) unsafe fn release(self, hold: Hold, compute: bool) {
        // SAFETY: This live slot holds either a pin or an uncached buffer.
        let entry = unsafe { *hold.entry };
        if entry.is_null() {
            // SAFETY: Only compute references clear their uncached slot.
            // Render drops the entire prefix after all releases.
            unsafe {
                self.give(*hold.buffer);
                if compute {
                    *hold.buffer = ptr::null_mut();
                }
            }
            return;
        }
        // SAFETY: This slot owns a pin. No other access overlaps unpin.
        match unsafe { (*entry).unpin() } {
            Release::Keep => {}
            Release::Remove => {
                // SAFETY: The lookup precedes compaction under the lock.
                let entries = unsafe { &*self.0.entries };
                if let Some(index) = entries[..self.count()].iter().position(|&p| p == entry) {
                    self.remove_at(index);
                } else {
                    // SAFETY: No table reference or reader remains.
                    unsafe { self.recycle(entry) };
                }
            }
            // SAFETY: The final pin of an already detached entry was released.
            Release::Recycle => unsafe { self.recycle(entry) },
        }
        // SAFETY: The pin slot belongs to the job, independent of the cache.
        unsafe { *hold.entry = ptr::null_mut() };
    }

    /// # Safety
    /// Supply a null or owned buffer during backend replacement.
    unsafe fn discard(self, buffer: Buffer) {
        // SAFETY: The old backend and all outstanding buffers remain live
        // through the clear. Skip device calls if initialization failed.
        if !buffer.is_null() && unsafe { *self.0.ready } {
            // SAFETY: The buffer has no readers and is being discarded.
            unsafe { v3d::destroy_buffer(self.0.device, buffer) };
        }
    }

    pub(crate) fn clear(self) {
        // A backend change destroys eligible buffers in table order without
        // returning them to the reuse pool. Outstanding pins survive detach.
        for index in 0..self.count() {
            // SAFETY: These table slots remain allocated until reset.
            let entry = unsafe { (*self.0.entries)[index] };
            // SAFETY: Only live, non-null entries have a surface to release.
            if !entry.is_null() && unsafe { (*entry).detach() } {
                // SAFETY: This is the final owner of both allocations.
                unsafe {
                    self.discard((*entry).destination.bo.cast());
                    (self.0.free)(entry.cast());
                }
            }
            // SAFETY: No compaction occurs during clear.
            unsafe { (*self.0.entries)[index] = ptr::null_mut() };
        }
        // SAFETY: The table is empty. The pool remains stable until reset.
        unsafe {
            *self.0.count = 0;
            *self.0.bytes = 0;
            for index in 0..*self.0.pooled as usize {
                self.discard((*self.0.pool)[index]);
                (*self.0.pool)[index] = ptr::null_mut();
            }
            *self.0.pooled = 0;
        }
    }
}

/// # Safety
/// Lend the locked tables described by Cache::locked.
// SAFETY: Sole native invalidation entry in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cache_invalidate(ops: &Ops, handle: u32, sid: u32) {
    // SAFETY: The caller retains the tables and device under the lock.
    unsafe { Cache::locked(ops) }.invalidate(handle, sid);
}

#[repr(C)]
struct Buffers {
    scratch: [Buffer; 2],
    arena: *const Buffer,
    count: u32,
    job: *mut c_void,
    visibility: *const [Buffer; MAX_COUNTERS / COUNTERS],
    modes: *mut c_void,
    pool: *mut c_void,
    wrappers: *mut c_void,
}

#[repr(C)]
pub(crate) struct PassOps {
    cache: &'static Ops,
    start: unsafe extern "C" fn(*mut c_void) -> Buffers,
    count: unsafe extern "C" fn(*mut c_void) -> u32,
    shadow: unsafe extern "C" fn(*mut c_void, u32) -> Hold,
    reset: unsafe extern "C" fn(*mut c_void),
    pools: *const [*mut c_void; 16],
    busy: *mut [bool; 16],
}

const _: () = {
    assert!(size_of::<Buffers>() == 72 && align_of::<Buffers>() == 8);
    assert!(offset_of!(Buffers, scratch) == 0 && MAX_COUNTERS / COUNTERS == 32);
    assert!(offset_of!(Buffers, arena) == 16 && offset_of!(Buffers, count) == 24);
    assert!(offset_of!(Buffers, job) == 32 && offset_of!(Buffers, visibility) == 40);
    assert!(offset_of!(Buffers, modes) == 48 && offset_of!(Buffers, pool) == 56);
    assert!(offset_of!(Buffers, wrappers) == 64);
    assert!(size_of::<PassOps>() == 56 && align_of::<PassOps>() == 8);
    assert!(offset_of!(PassOps, cache) == 0 && offset_of!(PassOps, start) == 8);
    assert!(offset_of!(PassOps, count) == 16 && offset_of!(PassOps, shadow) == 24);
    assert!(offset_of!(PassOps, reset) == 32 && offset_of!(PassOps, pools) == 40);
    assert!(offset_of!(PassOps, busy) == 48);
};

impl PassOps {
    /// # Safety
    /// The cache is locked and obeys Cache::locked.
    pub(crate) unsafe fn cache(&self) -> Cache<'_> {
        // SAFETY: The cache operations live for the entire critical section.
        unsafe { Cache::locked(self.cache) }
    }

    /// # Safety
    /// Retain the locked pass with its exclusive prefix of acquired shadows.
    pub(crate) unsafe fn release_shadows(&self, pass: *mut c_void) {
        // SAFETY: The lock and pass protect the prefix up to reset.
        let cache = unsafe { self.cache() };
        // SAFETY: Query the live pass once before releasing its pins.
        for index in 0..unsafe { (self.count)(pass) } {
            // SAFETY: Each selected slot owns one pin or uncached buffer.
            unsafe { cache.release((self.shadow)(pass, index), false) };
        }
        // SAFETY: All pins are released. Drop both shadow cursors.
        unsafe { (self.reset)(pass) };
    }

    /// # Safety
    /// Transfer the locked pass after cancellation, completion or dequeue.
    /// No callbacks may retain pass storage or pending work. A failed
    /// setup leaves unused slots zeroed and every owned allocation live.
    pub(crate) unsafe fn release(&self, pass: *mut c_void) {
        // SAFETY: The release projection only lends fields of the locked pass.
        let (cache, buffers) = unsafe { (self.cache(), (self.start)(pass)) };
        // SAFETY: The pass exclusively owns its retired job and all non-null
        // visibility buffers. Each release sees the original device.
        unsafe {
            v3d::destroy_job(buffers.job);
            for index in 0..MAX_COUNTERS / COUNTERS {
                let buffer = (*buffers.visibility)[index];
                if !buffer.is_null() {
                    v3d::destroy_buffer(self.cache.device, buffer);
                }
            }
            (self.cache.free)(buffers.modes);
        }
        for buffer in buffers.scratch {
            // SAFETY: Each non-null scratch BO belongs to this pass.
            unsafe { cache.give(buffer) };
        }
        // SAFETY: The pass still owns its shadow prefix and its pool slot.
        unsafe { self.release_shadows(pass) };
        if !buffers.pool.is_null() {
            // SAFETY: The two disjoint tables are locked. A released pool
            // retains its backing allocations until another reservation.
            unsafe {
                for (i, &pool) in (&*self.pools).iter().enumerate() {
                    if pool == buffers.pool {
                        (*self.busy)[i] = false;
                    }
                }
            }
        }
        for index in 0..buffers.count as usize {
            // SAFETY: The pass retains its initialized upload arena prefix.
            unsafe { cache.give(*buffers.arena.add(index)) };
        }
        // SAFETY: Only wrappers and the pass itself still need freeing.
        unsafe {
            Wrappers::release(buffers.wrappers, self.cache.free);
            (self.cache.free)(pass);
        }
    }
}

/// # Safety
/// Transfer one locked, unqueued pass as described by PassOps::release.
// SAFETY: Sole native cancellation and completion release in mfcs_shadow.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_release_pass(ops: &PassOps, pass: *mut c_void) {
    // SAFETY: The caller relinquishes ownership under the compiler lock.
    unsafe { ops.release(pass) };
}
