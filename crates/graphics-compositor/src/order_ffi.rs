//! order.h ABI. The native compositor lends its locked job storage anew
//! between operations. A callback may replace either recording.
#![allow(
    unsafe_code,
    reason = "Native compositor jobs, BO addresses and platform operations"
)]

use crate::batch::{Batch, SurfaceRef};
use crate::display::Target;
use crate::flight::Queue;
#[cfg(feature = "comparison")]
use crate::order::Clear;
use crate::order::{self, Jobs, Raster, State};
use crate::recording::Recording;
use crate::schedule::HeldClear;
use crate::storage::Buffer;
use core::ffi::{CStr, c_char, c_void};

#[repr(C)]
pub(crate) struct Native {
    open: *mut Recording,
    parked: *mut Recording,
    queue: *mut Queue,
    held: *mut HeldClear,
    cache: *mut bool,
    load: *const u32,
    pub(crate) color: *const [f32; 4],
    asynchronous: unsafe extern "C" fn() -> bool,
    off: unsafe extern "C" fn(*const c_char) -> bool,
    copy_job: unsafe extern "C" fn(bool),
    save_clear: unsafe extern "C" fn(),
    begin_clear: unsafe extern "C" fn() -> bool,
    finish: unsafe extern "C" fn(bool, bool),
    wait: unsafe extern "C" fn(),
    clock: unsafe extern "C" fn() -> u64,
    elapsed: unsafe extern "C" fn(u64),
}

// The function table is immutable. Only state() borrows the globals, so a
// native callback can use a nested driver once the state borrow ends.
pub(crate) struct Driver<'a>(&'a Native);

impl Native {
    /// # Safety
    /// Hold g_lock for this driver's lifetime. Grant exclusive access to the
    /// state between synchronous native callbacks as specified by order.h.
    /// Nested access may occur only while no state borrow is live.
    pub(crate) unsafe fn driver(&self) -> Driver<'_> {
        Driver(self)
    }
}

impl Jobs for Driver<'_> {
    fn state(&mut self) -> State<'_> {
        let native = self.0;
        // SAFETY: order.h requires disjoint initialized globals under g_lock.
        // The exclusive borrow of this driver ends before any native callback.
        // mf_job_begin and mfws_clear initialize all four clear components for
        // MF_LOAD_CLEAR (2). Never inspect an inactive job's load or color.
        unsafe {
            let open = &mut *native.open;
            let clear = (open.active && *native.load == 2).then(|| *native.color);
            State {
                open,
                parked: &mut *native.parked,
                queue: &mut *native.queue,
                held: &mut *native.held,
                cache: &mut *native.cache,
                clear,
            }
        }
    }

    fn asynchronous(&self) -> bool {
        // SAFETY: Synchronous backend query under the caller's lock.
        unsafe { (self.0.asynchronous)() }
    }

    fn off(&self, word: &CStr) -> bool {
        // SAFETY: The NUL-terminated switch name lives through the query.
        unsafe { (self.0.off)(word.as_ptr()) }
    }

    fn copy_job(&mut self, restoring: bool) {
        // SAFETY: The active source survives the native storage copy. Its
        // receipt ownership is transferred immediately after this callback.
        unsafe { (self.0.copy_job)(restoring) }
    }

    fn save_clear(&mut self) {
        // SAFETY: The native clear-only job has closed and is ready to destroy.
        unsafe { (self.0.save_clear)() }
    }

    fn begin_clear(&mut self) -> bool {
        // SAFETY: The held surface and color survive the displaced submission.
        unsafe { (self.0.begin_clear)() }
    }

    fn finish(&mut self, discard: bool, used_cache: bool) {
        // SAFETY: The closed job is consumed once. No state borrow survives.
        unsafe { (self.0.finish)(discard, used_cache) }
    }

    fn wait(&mut self) {
        // SAFETY: The locked queue remains available through all waits.
        unsafe { (self.0.wait)() }
    }

    fn clock(&self) -> u64 {
        // SAFETY: Native monotonic clock, no access to the borrowed state.
        unsafe { (self.0.clock)() }
    }

    fn elapsed(&self, ns: u64) {
        // SAFETY: Synchronous performance counter taking a duration by value.
        unsafe { (self.0.elapsed)(ns) }
    }
}

#[repr(C)]
struct View {
    home: *const u8,
    batch: *const u8,
    size: usize,
    buffers: *const *const Buffer,
    count: u32,
    twin: u32,
    target: SurfaceRef,
    dst: SurfaceRef,
    reads: *const SurfaceRef,
    nreads: u32,
    raster: Raster,
    rect: *const c_void,
    touches: unsafe extern "C" fn(*const c_void, *const c_void) -> bool,
    tracing: unsafe extern "C" fn() -> bool,
    trace: unsafe extern "C" fn(u32, bool, bool, bool),
}

impl View {
    /// # Safety
    /// The caller supplies the completed native job projection in order.h.
    /// Inline BO addresses are relative to home even when the job is parked.
    /// External BOs and the read list must remain live during these queries.
    unsafe fn passes(&self, target: Raster) -> bool {
        let reads = if self.nreads == 0 {
            &[]
        } else {
            // SAFETY: The input list has nreads initialized mfws_ref values.
            unsafe { core::slice::from_raw_parts(self.reads, self.nreads as usize) }
        };
        let reads_dst = || {
            if self.count == 0 {
                return false;
            }
            // SAFETY: Only the initialized prefix of the job's BO array is read.
            let list = unsafe { core::slice::from_raw_parts(self.buffers, self.count as usize) };
            let buffers = list.iter().map(|&bo| {
                let offset = bo.addr().wrapping_sub(self.home.addr());
                // Resolve inline storage using the copy's provenance. The job
                // can point to its target, twin, or a foreign texture wrapper.
                let resolved = if offset < self.size {
                    self.batch.wrapping_add(offset).cast::<Buffer>()
                } else {
                    bo
                };
                // SAFETY: Each entry points to a live, aligned mf_bo here.
                // Read only the initialized identity fields, never BO padding.
                let handle = unsafe { (*resolved).handle };
                let surface_id = if handle == self.target.handle {
                    0
                } else {
                    // SAFETY: Non-target BO wrappers carry an IOSurface ID or 0.
                    unsafe { (*resolved).surface_id }
                };
                SurfaceRef { handle, surface_id }
            });
            order::reads_buffer(self.target.handle, self.dst, buffers)
        };
        let untouched = || {
            !self.rect.is_null() && self.raster == target
                // SAFETY: A supplied rectangle and job remain live for mf_job_touches.
                && !unsafe { (self.touches)(self.batch.cast(), self.rect) }
        };
        // SAFETY: Native diagnostic hooks are synchronous, read-only queries.
        let tracing = unsafe { (self.tracing)() };
        let trace = tracing.then_some(|writes, samples, untouched| {
            // SAFETY: The trace receives only scalar values.
            unsafe { (self.trace)(self.dst.handle, writes, samples, untouched) }
        });
        order::passes(
            self.target,
            self.twin,
            self.dst,
            reads,
            reads_dst,
            untouched,
            trace,
        )
    }
}

/// # Safety
/// Lend the locked native state and callbacks per order.h. The optional
/// target key and the selected job view must remain valid through the read
/// queries, which complete before any transfer or submission.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_switch(
    native: &Native,
    dst: Option<&Target>,
    candidate: Batch,
    pixels: u64,
    view: &View,
) {
    order::switch(&mut Driver(native), dst, candidate, pixels, |target| {
        // SAFETY: The caller supplies the parked job when present, otherwise
        // the open job. The read queries run before either can be replaced.
        unsafe { view.passes(target) }
    });
}

/// # Safety
/// Supply the locked native state and synchronous callbacks per order.h.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_submit(native: &Native, mode: u32) -> bool {
    order::submit(&mut Driver(native), mode)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the locked native state and synchronous callbacks per order.h.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_restore(native: &Native) {
    order::restore(&mut Driver(native))
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the locked native state and synchronous callbacks per order.h.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_replay(native: &Native) {
    order::replay(&mut Driver(native))
}

/// # Safety
/// Supply the locked native state and synchronous callbacks per order.h.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_nowait(native: &Native) -> u64 {
    order::nowait(&mut Driver(native))
}

/// # Safety
/// Supply the locked order.h callbacks. The diagnostic reader may inspect
/// the shared switch cache only for the duration of this call.
// SAFETY: Unique definition matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_selective_flush(native: &Native) -> bool {
    order::selective_flush(&Driver(native))
}

/// # Safety
/// Supply locked native storage per order.h. On a held clear, provide
/// count readable, disjoint handles for this call. Null is valid at zero.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_flush_for(
    native: &Native,
    handles: *const u32,
    count: u32,
) -> bool {
    order::flush_for(&mut Driver(native), |held| {
        let reads = if count == 0 {
            &[]
        } else {
            // SAFETY: Only borrowed while testing the active clear.
            unsafe { core::slice::from_raw_parts(handles, count as usize) }
        };
        held.needed(0, true, reads)
    })
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply locked native storage per order.h and a separate target key.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_clear(native: &Native, dst: Target) -> Clear {
    order::clear(&mut Driver(native), &dst)
}

/// # Safety
/// Supply locked native storage per order.h and a separate target key.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_take(native: &Native, dst: Target, held_matches: bool) -> bool {
    order::take(&mut Driver(native), &dst, held_matches)
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Native>() == 128 && align_of::<Native>() == 8);
    assert!(offset_of!(Native, open) == 0 && offset_of!(Native, parked) == 8);
    assert!(offset_of!(Native, queue) == 16 && offset_of!(Native, held) == 24);
    assert!(offset_of!(Native, cache) == 32 && offset_of!(Native, load) == 40);
    assert!(offset_of!(Native, color) == 48 && offset_of!(Native, asynchronous) == 56);
    assert!(offset_of!(Native, off) == 64 && offset_of!(Native, copy_job) == 72);
    assert!(offset_of!(Native, save_clear) == 80 && offset_of!(Native, begin_clear) == 88);
    assert!(offset_of!(Native, finish) == 96 && offset_of!(Native, wait) == 104);
    assert!(offset_of!(Native, clock) == 112 && offset_of!(Native, elapsed) == 120);
    assert!(size_of::<View>() == 128 && align_of::<View>() == 8);
    assert!(offset_of!(View, home) == 0 && offset_of!(View, batch) == 8);
    assert!(offset_of!(View, size) == 16 && offset_of!(View, buffers) == 24);
    assert!(offset_of!(View, count) == 32 && offset_of!(View, twin) == 36);
    assert!(offset_of!(View, target) == 40 && offset_of!(View, dst) == 48);
    assert!(offset_of!(View, reads) == 56 && offset_of!(View, nreads) == 64);
    assert!(offset_of!(View, raster) == 68 && offset_of!(View, rect) == 96);
    assert!(offset_of!(View, touches) == 104 && offset_of!(View, tracing) == 112);
    assert!(offset_of!(View, trace) == 120);
};
