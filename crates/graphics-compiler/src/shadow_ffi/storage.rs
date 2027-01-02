//! Buffer reuse, shadow lifetime and pass destruction under the compiler
//! lock. Each device buffer survives through its last reader.
//! No table or entry borrow spans a device operation.

use crate::compiler_ffi::{free, startup};
use crate::pass::{COUNTERS, MAX_COUNTERS, Texture};
use crate::pass_ffi::{Record, wrappers::Wrappers};
use crate::shadow::cache::{self, Entry, Release};
use crate::shadow::{self, BufferPool, CAPACITY, Key, MipStore, POOL_CAPACITY, Removals, Slot};
use core::cell::UnsafeCell;
use core::ffi::{CStr, c_void};
use core::ptr::{self, NonNull};
use pectin_graphics_layout::transfer::{Buffer as Bo, Surface};
use pectin_graphics_v3d::compiler as v3d;

type Buffer = *mut c_void;

// A pass checks out one pool until cancellation or retirement. The texture
// cache and transient BO pool are shared by compute and render submissions.
struct Tables {
    entries: [*mut Entry; CAPACITY],
    count: u32,
    bytes: u64,
    clock: u64,
    pool: [Buffer; POOL_CAPACITY],
    pooled: u32,
    pools: [Buffer; 16],
    busy: [bool; 16],
}

struct Locked(UnsafeCell<Tables>);

// SAFETY: Every user enters through Cache::locked under the compiler mutex.
// A single-threaded offline fixture owns the same tables exclusively. Only
// field borrows are formed, ending before another operation can change them.
unsafe impl Sync for Locked {}

static TABLES: Locked = Locked(UnsafeCell::new(Tables {
    entries: [ptr::null_mut(); CAPACITY],
    count: 0,
    bytes: 0,
    clock: 0,
    pool: [ptr::null_mut(); POOL_CAPACITY],
    pooled: 0,
    pools: [ptr::null_mut(); 16],
    busy: [false; 16],
}));

pub(crate) struct Hold {
    pub(super) entry: *mut *mut Entry,
    pub(super) buffer: *mut Buffer,
}

#[derive(Clone, Copy)]
pub(crate) struct Cache<'a> {
    tables: *mut Tables,
    state: &'a startup::State,
}

impl Cache<'_> {
    /// # Safety
    /// Hold the compiler mutex throughout use, or own the entire compiler
    /// in a single-threaded offline fixture. The active device must retain
    /// every allocation until it is returned or discarded.
    pub(crate) unsafe fn locked() -> Self {
        Self {
            tables: TABLES.0.get(),
            state: startup::state(),
        }
    }

    pub(crate) fn pools(self) -> *mut [Buffer; 16] {
        // SAFETY: The stationary pool table is protected by the compiler
        // mutex. The caller ends its reservation before another snapshot.
        unsafe { &raw mut (*self.tables).pools }
    }

    pub(crate) fn busy(self) -> *mut [bool; 16] {
        // SAFETY: This separate table stays live for the same reservation.
        unsafe { &raw mut (*self.tables).busy }
    }

    pub(super) fn clock(self) -> *mut u64 {
        // SAFETY: Only a locked acquisition advances the shared LRU clock.
        unsafe { &raw mut (*self.tables).clock }
    }

    #[cfg(native_mip_cache)]
    pub(crate) fn first(self) -> pectin_graphics_layout::transfer::Surface {
        assert_ne!(self.count(), 0);
        // SAFETY: The locked table owns every entry in its active prefix.
        unsafe { (*(*self.tables).entries[0]).destination }
    }

    pub(crate) fn count(self) -> usize {
        // SAFETY: Only this controller changes the active prefix.
        unsafe { (*self.tables).count as usize }
    }

    pub(super) fn select(
        self,
        key: &Key,
        render: bool,
    ) -> (*mut Entry, shadow::Acquisition, usize) {
        let count = self.count().min(CAPACITY);
        // SAFETY: The locked table contains live metadata in its active
        // prefix. Its borrow ends before a miss can evict any entry.
        let entries = unsafe { &(*self.tables).entries }[..count]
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
            (*self.tables).entries[count] = entry;
            (*self.tables).count += 1;
            (*self.tables).bytes += u64::from(bytes);
        }
    }

    fn snapshot(self) -> BufferPool {
        // SAFETY: The compiler lock protects the initialized prefix and
        // all of its retained device allocations.
        unsafe {
            let mut pool = BufferPool {
                count: (*self.tables).pooled,
                ..BufferPool::default()
            };
            for (i, size) in pool.size[..pool.count as usize].iter_mut().enumerate() {
                let bo = (*self.tables).pool[i].cast::<Bo>();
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
            let pool = &mut (*self.tables).pool;
            let count = (*self.tables).pooled as usize;
            let buffer = pool[index];
            pool.copy_within(index + 1..count, index);
            pool[count - 1] = ptr::null_mut();
            (*self.tables).pooled -= 1;
            buffer
        }
    }

    pub(crate) fn acquire(self, bytes: u32, mapped: bool, tag: &CStr) -> Option<NonNull<Bo>> {
        let Some(index) = self.snapshot().take(bytes, mapped) else {
            // SAFETY: The locked device owns the backend. No table borrow
            // extends over a new allocation or the synchronous tag copy.
            return NonNull::new(unsafe {
                v3d::create_buffer(self.state.device, bytes, tag, mapped).cast()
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
                used: (*self.tables).bytes,
                count: (*self.tables).count,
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
            unsafe { v3d::destroy_buffer(self.state.device, buffer) };
            return;
        };
        for _ in 0..evict {
            // SAFETY: The plan removes a live prefix in FIFO order.
            unsafe { v3d::destroy_buffer(self.state.device, self.remove_buffer(0)) };
        }
        // SAFETY: The plan reserves one slot at the end of the live prefix.
        unsafe {
            (*self.tables).pool[(*self.tables).pooled as usize] = buffer;
            (*self.tables).pooled += 1;
        }
    }

    pub(super) fn slots(self, slots: &mut [Slot; CAPACITY]) {
        for (i, slot) in slots[..self.count()].iter_mut().enumerate() {
            // SAFETY: Every published entry owns a live destination BO.
            // No removal or device operation runs during this snapshot.
            unsafe {
                let entry = &*(*self.tables).entries[i];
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
            free(entry.cast());
        }
    }

    fn remove_at(self, index: usize) {
        let count = self.count();
        assert!(index < count);
        // SAFETY: The index belongs to the current locked prefix. No
        // reference to the entry or table overlaps the cache update.
        let entry = unsafe { (*self.tables).entries[index] };
        // SAFETY: The active entry owns its native surface and optional BO.
        let buffer = unsafe { (*entry).destination.bo };
        if !buffer.is_null() {
            // SAFETY: The current entry remains counted until compaction.
            let bytes = unsafe { (*buffer).size };
            // SAFETY: The byte total is exclusive under the lock.
            unsafe { (*self.tables).bytes = ((*self.tables).bytes).wrapping_sub(u64::from(bytes)) };
        }
        // SAFETY: The exclusive table holds count distinct live entries.
        // A detached entry stays alive until its final reader releases it.
        unsafe {
            let entries = &mut (*self.tables).entries;
            entries.copy_within(index + 1..count, index);
            entries[count - 1] = ptr::null_mut();
            (*self.tables).count -= 1;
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
    /// Retain the stored buffer and a disjoint immutable root through
    /// cache invalidation. The caller has selected a stored mip level.
    pub(crate) unsafe fn store_mip(self, surface: &Surface, root: &Texture, generation: u64) {
        // SAFETY: This stored mip owns a live destination buffer.
        let handle = unsafe { (*surface.bo).handle };
        let key = Key::new(root, surface.format);
        let mut store = MipStore::new(surface, root, generation);
        // SAFETY: Each active pointer identifies distinct, aligned metadata.
        // Pinned readers cannot access it under the lock. The iterator and
        // its borrows expire before removal can compact or free entries.
        let entries = unsafe { &(*self.tables).entries }[..self.count()]
            .iter()
            .map(|&entry| {
                // SAFETY: The live prefix is exclusive for this iteration.
                unsafe { entry.as_mut() }
            });
        let plan = cache::store_mip(entries, handle, &key, &mut store);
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
                let entries = unsafe { &(*self.tables).entries };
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
        if !buffer.is_null() && unsafe { *self.state.ready } {
            // SAFETY: The buffer has no readers and is being discarded.
            unsafe { v3d::destroy_buffer(self.state.device, buffer) };
        }
    }

    pub(crate) fn clear(self) {
        // A backend change destroys eligible buffers in table order without
        // returning them to the reuse pool. Outstanding pins survive detach.
        for index in 0..self.count() {
            // SAFETY: These table slots remain allocated until reset.
            let entry = unsafe { (*self.tables).entries[index] };
            // SAFETY: Only live, non-null entries have a surface to release.
            if !entry.is_null() && unsafe { (*entry).detach() } {
                // SAFETY: This is the final owner of both allocations.
                unsafe {
                    self.discard((*entry).destination.bo.cast());
                    free(entry.cast());
                }
            }
            // SAFETY: No compaction occurs during clear.
            unsafe { (*self.tables).entries[index] = ptr::null_mut() };
        }
        // SAFETY: The table is empty. The pool remains stable until reset.
        unsafe {
            (*self.tables).count = 0;
            (*self.tables).bytes = 0;
            for index in 0..(*self.tables).pooled as usize {
                self.discard((*self.tables).pool[index]);
                (*self.tables).pool[index] = ptr::null_mut();
            }
            (*self.tables).pooled = 0;
        }
    }
}

pub(crate) fn invalidate_buffer(handle: u32) {
    if handle == 0 {
        return;
    }
    // SAFETY: External buffer owners enter unlocked and keep the allocation
    // live until the compiler has discarded its matching shadow entries.
    unsafe {
        startup::locked(|_| Cache::locked().invalidate(handle, 0));
    }
}

// SAFETY: Metal supplies a BO handle as declared in mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfcs_invalidate_bo(handle: u32) {
    invalidate_buffer(handle);
}

const _: () = assert!(MAX_COUNTERS / COUNTERS == 32);

impl Cache<'_> {
    /// # Safety
    /// Retain the locked pass with its exclusive prefix of acquired shadows.
    pub(crate) unsafe fn release_shadows(self, pass: *mut c_void) {
        // SAFETY: The lock and pass protect the prefix up to reset.
        unsafe { super::Shadows::of(pass.cast()).release(self) };
    }

    /// # Safety
    /// Transfer the locked pass after cancellation, completion or dequeue.
    /// No callbacks may retain pass storage or pending work. A failed
    /// setup leaves unused slots zeroed and every owned allocation live.
    pub(crate) unsafe fn release_pass(self, pass: *mut c_void) {
        let record = pass.cast::<Record>();
        // SAFETY: No compositor or device accesses the retired job or its
        // visibility buffers. Keep the pass storage live through all releases.
        unsafe {
            v3d::destroy_job((&raw mut (*record).job).cast());
            for buffer in (*record).vis_bo {
                if !buffer.is_null() {
                    v3d::destroy_buffer(self.state.device, buffer.cast());
                }
            }
            free((*record).vis_mode.cast());
        }
        // SAFETY: The scratch pair and pool slot remain stationary. Each
        // non-null scratch BO transfers to the cache before shadow reset.
        let reserved = unsafe {
            for buffer in (*record).zs_scratch {
                self.give(buffer.cast());
            }
            self.release_shadows(pass);
            (*record).pool
        };
        if !reserved.is_null() {
            // SAFETY: The two disjoint tables are locked. A released pool
            // retains its backing allocations until another reservation.
            unsafe {
                for (i, &pool) in (*self.tables).pools.iter().enumerate() {
                    if pool == reserved {
                        (*self.tables).busy[i] = false;
                    }
                }
            }
        }
        // SAFETY: Recycle only the initialized prefix of the arena. Once
        // those buffers have been returned, free the wrappers and pass last.
        unsafe {
            for index in 0..(*record).narena as usize {
                self.give((*record).arena[index].cast());
            }
            Wrappers::release((*record).wraps);
            free(pass);
        }
    }
}
