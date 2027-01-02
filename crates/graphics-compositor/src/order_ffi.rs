//! order.h ABI. The native compositor lends its locked job storage anew
//! between operations. A callback may replace either recording.
#![allow(
    unsafe_code,
    reason = "Native compositor jobs, BO addresses and platform operations"
)]

mod access;

use crate::batch::{Batch, SurfaceRef};
use crate::display::Target;
use crate::flight::Queue;
use crate::order::{self, Jobs, Raster, State};
use crate::recording::Recording;
use crate::runtime_ffi::Session;
use crate::schedule::HeldClear;
use crate::storage::Buffer;
use access::{Buffers, Incoming};
use core::ffi::{CStr, c_void};

// The parked batch is a byte copy of the open batch. Its embedded BO
// addresses still refer to the original. Never borrow this whole record.
#[repr(C)]
pub(crate) struct BatchStorage {
    pub(crate) record: Recording,
    pub(crate) dst: crate::drawing_ffi::Source,
    dst_bo: Buffer,
    twin_bo: Buffer,
    job: crate::v3d::JobStorage,
    foreign: crate::storage::Foreign,
    uploads: [crate::storage::Snapshot; crate::recording::MAX_UPLOADS],
    pub(crate) blur: [u8; 80],
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<BatchStorage>() == 8272 && align_of::<BatchStorage>() == 8);
    assert!(offset_of!(BatchStorage, record) == 0 && offset_of!(BatchStorage, dst) == 192);
    assert!(offset_of!(BatchStorage, dst_bo) == 376 && offset_of!(BatchStorage, twin_bo) == 448);
    assert!(offset_of!(BatchStorage, job) == 520 && offset_of!(BatchStorage, foreign) == 2680);
    assert!(offset_of!(BatchStorage, uploads) == 5888 && offset_of!(BatchStorage, blur) == 8192);
};

#[repr(C)]
pub(crate) struct Native {
    pub(crate) open: *mut BatchStorage,
    parked: *mut BatchStorage,
    queue: *mut Queue,
    held: *mut HeldClear,
    cache: *mut bool,
    pub(crate) load: *const u32,
    pub(crate) color: *const [f32; 4],
    switches: *mut crate::runtime::Switches,
    read: Option<unsafe extern "C" fn(*mut u8, usize)>,
    pool: *const crate::pool_ffi::Operations<'static>,
    pub(crate) finish: *const crate::flight_ffi::Finish<'static>,
}

// The function table is immutable. Only state() borrows the globals, so a
// native callback can use a nested driver once the state borrow ends.
pub(crate) struct Driver<'a>(&'a Native);

impl Native {
    /// # Safety
    /// Hold g_lock. Supply a live target and release any state borrows before
    /// the pool can replay a clear, rotate slots or start a new recording.
    pub(crate) unsafe fn begin(&self, dst: *const c_void, clear: Option<[f32; 4]>) -> bool {
        // SAFETY: The immutable pool table belongs to this locked controller.
        unsafe { (*self.pool).begin(dst, clear) }
    }

    /// # Safety
    /// Hold g_lock with the held clear available for a read-only query.
    pub(crate) unsafe fn held_matches(&self, target: &Target) -> bool {
        // SAFETY: The saved surface has initialized layout only while held.
        unsafe { (*self.held).active && (*self.pool).held_matches(target) }
    }

    /// # Safety
    /// Hold g_lock and release all queue and recording borrows. The slot must
    /// be valid for the current backend, including after a replacement.
    pub(crate) unsafe fn wait_slot(&self, slot: i32) {
        // SAFETY: The shared wait table and backend pointer are live under the lock.
        let ops = unsafe { &*self.finish };
        // SAFETY: The caller releases all storage borrows before waiting.
        unsafe { ops.waits.wait_slot(*ops.client, slot) }
    }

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
            // Both native variants start with the recording at offset zero.
            let open = &mut *native.open.cast::<Recording>();
            let clear = (open.active && *native.load == 2).then(|| *native.color);
            State {
                open,
                parked: &mut *native.parked.cast::<Recording>(),
                queue: &mut *native.queue,
                held: &mut *native.held,
                cache: &mut *native.cache,
                clear,
            }
        }
    }

    fn asynchronous(&self) -> bool {
        // SAFETY: The locked device storage is stationary before and after
        // initialization. Only the built-in IOKit backend provides a client.
        unsafe { crate::v3d::asynchronous((*self.0.finish).device) }
    }

    fn off(&self, word: &CStr) -> bool {
        {
            let Some(read) = self.0.read else {
                return false;
            };
            // SAFETY: The diagnostic cache is exclusively available under
            // g_lock. The reader cannot reenter the compositor or retain bytes.
            unsafe {
                (*self.0.switches).off(self.clock(), word.to_bytes(), |bytes| {
                    read(bytes.as_mut_ptr(), bytes.len())
                })
            }
        }
    }

    fn copy_job(&mut self, restoring: bool) {
        {
            let (from, to) = if restoring {
                (self.0.parked, self.0.open)
            } else {
                (self.0.open, self.0.parked)
            };
            // SAFETY: Both stationary batches are exclusively available and
            // disjoint. Copy without reading inactive bytes or relocating any
            // BO address. The scheduler transfers receipt ownership next.
            unsafe { from.copy_to_nonoverlapping(to, 1) }
        }
    }

    fn save_clear(&mut self) {
        // SAFETY: The closed job exclusively owns the saved client descriptor.
        // Copy all bytes into the separate held surface before releasing it.
        unsafe {
            let pool = &*self.0.pool;
            pool.saved.copy_to_nonoverlapping(pool.held, 1);
            crate::v3d::destroy_job((*self.0.finish).job)
        }
    }

    fn begin_clear(&mut self) -> bool {
        // SAFETY: Replay deactivated the held clear without replacing its
        // surface or color. Copy the color before the pool borrows state.
        unsafe {
            let color = (*self.0.held).color;
            let pool = &*self.0.pool;
            pool.begin(pool.held.cast(), Some(color))
        }
    }

    fn finish(&mut self, discard: bool, used_cache: bool) {
        // SAFETY: The closed job is consumed once. No state borrow survives.
        unsafe { crate::flight_ffi::finish(self.0, &*self.0.finish, discard, used_cache) }
    }

    fn wait(&mut self) {
        // SAFETY: No state borrow survives this call. The backend remains
        // live across the drain and any associated recovery.
        unsafe {
            let ops = &*self.0.finish;
            ops.waits.wait_all(*ops.client, false)
        }
    }

    fn clock(&self) -> u64 {
        crate::now_ns()
    }

    fn elapsed(&self, ns: u64) {
        crate::v3d::record_mfws(ns);
    }
}

struct View {
    buffers: Buffers,
    job: *const c_void,
    failed: bool,
    second_store: bool,
    copy: bool,
}

impl View {
    /// # Safety
    /// The caller supplies the completed native job projection in order.h.
    /// Inline BO addresses are relative to home even when the job is parked.
    /// External BOs and the read list must remain live during these queries.
    unsafe fn passes(&self, target: Raster, incoming: &Incoming<'_>) -> bool {
        let (touches, job) = (crate::v3d::job_touches, self.job);
        let tracing = crate::v3d::tracing();
        let trace = tracing.then_some(|dst: u32, writes, samples, untouched| {
            // Preserve the formatter's second check after testing the read set.
            if crate::v3d::tracing() {
                let event = crate::runtime::report::Report::<160>::new(format_args!(
                    "B{}/w{}/r{}/a{}",
                    dst,
                    u8::from(writes),
                    u8::from(samples),
                    u8::from(untouched),
                ));
                crate::v3d::append_trace(event.text().to_bytes());
            }
        });
        // SAFETY: All referenced buffers, rectangles and read entries stay
        // live until the synchronous access and overlap checks complete.
        unsafe {
            self.buffers
                .passes(target, incoming, |rect| touches(job, rect), trace)
        }
    }
}

impl Native {
    /// # Safety
    /// Hold g_lock without outstanding job or recording borrows. Finish
    /// all read queries before moving either batch.
    unsafe fn candidate(&self, parked: bool) -> View {
        let batch = if parked { self.parked } else { self.open };
        // SAFETY: The active BO list comes from the parked job if present.
        // Status flags always belong to the open job. Both native batches
        // retain these initialized fields even when no pass is recording.
        unsafe {
            let job = &raw const (*batch).job;
            let state = crate::v3d::job_view(&raw const (*self.open).job, job);
            View {
                buffers: Buffers {
                    home: self.open.cast(),
                    batch: batch.cast(),
                    size: size_of::<BatchStorage>(),
                    buffers: state.buffers.cast(),
                    count: state.count,
                    twin: (*batch).twin_bo.handle,
                    target: (*batch).dst.reference,
                },
                job: job.cast(),
                failed: state.failed,
                second_store: state.second_store,
                copy: state.copy,
            }
        }
    }

    /// # Safety
    /// Hold g_lock and release any state borrows. Supply the read list and
    /// optional rectangle for this operation through the synchronous query.
    unsafe fn switch(&self, dst: Option<&Target>, pixels: u64, incoming: Incoming<'_>) {
        let mut jobs = Driver(self);
        let parked = jobs.state().parked.active;
        // SAFETY: No state borrow survives the projection. Only the parked
        // job, when present, can let this work pass.
        let view = unsafe { self.candidate(parked) };
        let candidate = Batch::snapshot(&jobs.state(), view.failed, view.second_store, view.copy);
        order::switch(&mut jobs, dst, candidate, pixels, |target| {
            // SAFETY: The scheduler completes all read queries before either
            // job can move. Inline wrapper addresses still refer to home.
            unsafe { view.passes(target, &incoming) }
        });
    }

    /// # Safety
    /// Hold g_lock without outstanding state borrows. The target and read
    /// references must describe the same validated draw or hardware clear.
    pub(crate) unsafe fn switch_target(
        &self,
        target: &Target,
        dst: SurfaceRef,
        reads: &[SurfaceRef],
        area: Option<(Raster, crate::geometry::Rect)>,
    ) {
        let incoming = Incoming {
            dst,
            reads: reads.as_ptr(),
            nreads: reads.len() as u32,
            area: area
                .as_ref()
                .map(|(raster, rect)| (raster, core::ptr::from_ref(rect).cast())),
        };
        let pixels = u64::from(target.width) * u64::from(target.height);
        // SAFETY: The draw's read list and rectangle outlive the switch.
        unsafe { self.switch(Some(target), pixels, incoming) }
    }
}

/// # Safety
/// Supply locked order.h storage. The independent caller lends nreads
/// initialized references through any read query. Null is valid at zero.
pub(crate) unsafe fn submit_before(
    native: &Native,
    dst: SurfaceRef,
    pixels: u64,
    reads: *const SurfaceRef,
    nreads: u32,
) {
    let incoming = Incoming {
        dst,
        reads,
        nreads,
        area: None,
    };
    // SAFETY: The external work has no resumable target or read rectangle.
    unsafe { native.switch(None, pixels, incoming) }
}

/// # Safety
/// Enter without g_lock. Supply a synchronous, non-reentrant flush operation
/// and a session with the compositor mutex required by runtime.h.
unsafe fn timed_flush(session: &Session, caller: usize, work: impl FnOnce() -> bool) {
    // Start before acquiring the mutex to include any contention.
    let start = crate::now_ns();
    // SAFETY: The operation returns after releasing all job borrows.
    let had_work = unsafe { session.locked(work) };
    let elapsed = crate::now_ns().wrapping_sub(start);
    crate::v3d::record_flush(caller, elapsed, had_work);
}

/// # Safety
/// Supply an unlocked session protecting the order.h storage. The caller
/// address is an opaque performance key captured in the public native entry.
pub(crate) unsafe fn flush(session: &Session, native: &Native, caller: usize) {
    // SAFETY: Only the locked body accesses the job state.
    unsafe {
        timed_flush(session, caller, || {
            order::submit(&mut Driver(native), order::DRAIN)
        })
    };
}

/// # Safety
/// Supply the unlocked session as for pectin_flush. If a held clear is
/// inspected, lend count readable, disjoint handles. Null is valid at zero.
pub(crate) unsafe fn try_flush_for(
    session: &Session,
    native: &Native,
    caller: usize,
    handles: *const u32,
    count: u32,
    diagnostics: bool,
) -> bool {
    // SAFETY: Read the switch under the same mutex as every other diagnostic.
    // Release it before the ordinary native flush reacquires it and captures
    // its own caller. Neither flush bills this switch lookup.
    if diagnostics && !unsafe { session.locked(|| order::selective_flush(&Driver(native))) } {
        return false;
    }
    // SAFETY: The synchronous operation borrows the handles only if needed.
    unsafe { timed_flush(session, caller, || flush_for(native, handles, count)) };
    true
}

/// # Safety
/// Hold g_lock. Lend count readable handles if a held clear is inspected.
/// The caller may supply a null pointer at zero.
unsafe fn flush_for(native: &Native, handles: *const u32, count: u32) -> bool {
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

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<Native>() == 8);
    assert!(offset_of!(Native, open) == 0 && offset_of!(Native, parked) == 8);
    assert!(offset_of!(Native, queue) == 16 && offset_of!(Native, held) == 24);
    assert!(offset_of!(Native, cache) == 32 && offset_of!(Native, load) == 40);
    assert!(offset_of!(Native, color) == 48);
    {
        assert!(offset_of!(Native, pool) == 72 && offset_of!(Native, finish) == 80);
        assert!(offset_of!(Native, switches) == 56 && offset_of!(Native, read) == 64);
        assert!(size_of::<Native>() == 88);
    }
};
