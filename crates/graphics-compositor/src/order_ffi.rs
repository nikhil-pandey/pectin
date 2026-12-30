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
use crate::runtime_ffi::Session;
use crate::schedule::HeldClear;
use crate::storage::Buffer;
use core::ffi::{CStr, c_void};

#[cfg(feature = "comparison")]
type BatchStorage = Recording;

// The parked batch is a byte copy of the open batch. Its embedded BO
// addresses still refer to the original. Never borrow this whole record.
#[cfg(not(feature = "comparison"))]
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

#[cfg(not(feature = "comparison"))]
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
    #[cfg(feature = "comparison")]
    asynchronous: unsafe extern "C" fn() -> bool,
    #[cfg(feature = "comparison")]
    off: unsafe extern "C" fn(*const core::ffi::c_char) -> bool,
    #[cfg(not(feature = "comparison"))]
    switches: *mut crate::runtime::Switches,
    #[cfg(not(feature = "comparison"))]
    read: Option<unsafe extern "C" fn(*mut u8, usize)>,
    #[cfg(feature = "comparison")]
    copy_job: unsafe extern "C" fn(bool),
    #[cfg(feature = "comparison")]
    save_clear: unsafe extern "C" fn(),
    #[cfg(feature = "comparison")]
    begin_clear: unsafe extern "C" fn() -> bool,
    #[cfg(not(feature = "comparison"))]
    pool: *const crate::pool_ffi::Operations<'static>,
    #[cfg(not(feature = "comparison"))]
    pub(crate) finish: *const crate::flight_ffi::Finish<'static>,
    #[cfg(feature = "comparison")]
    finish: unsafe extern "C" fn(bool, bool),
    #[cfg(feature = "comparison")]
    wait: unsafe extern "C" fn(),
    #[cfg(feature = "comparison")]
    clock: unsafe extern "C" fn() -> u64,
    #[cfg(feature = "comparison")]
    elapsed: Option<unsafe extern "C" fn(u64)>,
}

// The function table is immutable. Only state() borrows the globals, so a
// native callback can use a nested driver once the state borrow ends.
pub(crate) struct Driver<'a>(&'a Native);

impl Native {
    #[cfg(not(feature = "comparison"))]
    /// # Safety
    /// Hold g_lock. Supply a live target and release any state borrows before
    /// the pool can replay a clear, rotate slots or start a new recording.
    pub(crate) unsafe fn begin(&self, dst: *const c_void, clear: Option<[f32; 4]>) -> bool {
        // SAFETY: The immutable pool table belongs to this locked controller.
        unsafe { (*self.pool).begin(dst, clear) }
    }

    #[cfg(not(feature = "comparison"))]
    /// # Safety
    /// Hold g_lock with the held clear available for a read-only query.
    pub(crate) unsafe fn held_matches(&self, target: &Target) -> bool {
        // SAFETY: The saved surface has initialized layout only while held.
        unsafe { (*self.held).active && (*self.pool).held_matches(target) }
    }

    #[cfg(not(feature = "comparison"))]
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
        #[cfg(feature = "comparison")]
        // SAFETY: Synchronous backend query under the caller's lock.
        unsafe {
            (self.0.asynchronous)()
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The locked device storage is stationary before and after
        // initialization. Only the built-in IOKit backend provides a client.
        unsafe {
            crate::v3d::asynchronous((*self.0.finish).device)
        }
    }

    fn off(&self, word: &CStr) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: The NUL-terminated switch name lives through the query.
        unsafe {
            (self.0.off)(word.as_ptr())
        }
        #[cfg(not(feature = "comparison"))]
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
        #[cfg(feature = "comparison")]
        // SAFETY: The fixture owns the storage copy and transfers its receipts.
        unsafe {
            (self.0.copy_job)(restoring)
        }
        #[cfg(not(feature = "comparison"))]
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
        #[cfg(feature = "comparison")]
        // SAFETY: The closed clear still owns its destination for replay.
        unsafe {
            (self.0.save_clear)()
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The closed job exclusively owns the saved client descriptor.
        // Copy all bytes into the separate held surface before releasing it.
        unsafe {
            let pool = &*self.0.pool;
            pool.saved.copy_to_nonoverlapping(pool.held, 1);
            crate::v3d::destroy_job((*self.0.finish).job)
        }
    }

    fn begin_clear(&mut self) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted clear survives the displaced submission.
        unsafe {
            (self.0.begin_clear)()
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Replay deactivated the held clear without replacing its
        // surface or color. Copy the color before the pool borrows state.
        unsafe {
            let color = (*self.0.held).color;
            let pool = &*self.0.pool;
            pool.begin(pool.held.cast(), Some(color))
        }
    }

    fn finish(&mut self, discard: bool, used_cache: bool) {
        #[cfg(feature = "comparison")]
        // SAFETY: The script owns the closed recording during this callback.
        unsafe {
            (self.0.finish)(discard, used_cache)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The closed job is consumed once. No state borrow survives.
        unsafe {
            crate::flight_ffi::finish(self.0, &*self.0.finish, discard, used_cache)
        }
    }

    fn wait(&mut self) {
        #[cfg(feature = "comparison")]
        // SAFETY: The script lends a synchronous drain under the queue lock.
        unsafe {
            (self.0.wait)()
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: No state borrow survives this call. The backend remains
        // live across the drain and any associated recovery.
        unsafe {
            let ops = &*self.0.finish;
            ops.waits.wait_all(*ops.client, false)
        }
    }

    fn clock(&self) -> u64 {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted clock has no access to the borrowed state.
        unsafe {
            (self.0.clock)()
        }
        #[cfg(not(feature = "comparison"))]
        crate::v3d::now_ns()
    }

    fn elapsed(&self, ns: u64) {
        #[cfg(feature = "comparison")]
        if let Some(elapsed) = self.0.elapsed {
            // SAFETY: The scripted counter accepts a duration by value.
            return unsafe { elapsed(ns) };
        }
        crate::v3d::record_mfws(ns);
    }
}

#[cfg_attr(feature = "comparison", repr(C))]
struct View {
    home: *const u8,
    batch: *const u8,
    size: usize,
    buffers: *const *const Buffer,
    count: u32,
    twin: u32,
    target: SurfaceRef,
    #[cfg(feature = "comparison")]
    dst: SurfaceRef,
    #[cfg(feature = "comparison")]
    reads: *const SurfaceRef,
    #[cfg(feature = "comparison")]
    nreads: u32,
    #[cfg(feature = "comparison")]
    raster: Raster,
    #[cfg(feature = "comparison")]
    rect: *const c_void,
    #[cfg(not(feature = "comparison"))]
    job: *const c_void,
    #[cfg(not(feature = "comparison"))]
    failed: bool,
    #[cfg(not(feature = "comparison"))]
    second_store: bool,
    #[cfg(not(feature = "comparison"))]
    copy: bool,
    #[cfg(feature = "comparison")]
    touches: unsafe extern "C" fn(*const c_void, *const c_void) -> bool,
    #[cfg(feature = "comparison")]
    tracing: unsafe extern "C" fn() -> bool,
    #[cfg(feature = "comparison")]
    trace: unsafe extern "C" fn(u32, bool, bool, bool),
}

// The external read list is needed only if a job can be parked or passed.
// A known read rectangle belongs exclusively to the first texture.
struct Incoming<'a> {
    dst: SurfaceRef,
    reads: *const SurfaceRef,
    nreads: u32,
    area: Option<(&'a Raster, *const c_void)>,
}

impl View {
    /// # Safety
    /// The caller supplies the completed native job projection in order.h.
    /// Inline BO addresses are relative to home even when the job is parked.
    /// External BOs and the read list must remain live during these queries.
    unsafe fn passes(&self, target: Raster, incoming: &Incoming<'_>) -> bool {
        let dst = incoming.dst;
        let reads = if incoming.nreads == 0 {
            &[]
        } else {
            // SAFETY: The input list has nreads initialized mfws_ref values.
            unsafe { core::slice::from_raw_parts(incoming.reads, incoming.nreads as usize) }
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
            order::reads_buffer(self.target.handle, dst, buffers)
        };
        let untouched = || {
            #[cfg(feature = "comparison")]
            let (touches, job) = (self.touches, self.batch.cast());
            #[cfg(not(feature = "comparison"))]
            let (touches, job) = (crate::v3d::job_touches, self.job);
            incoming.area.is_some_and(|(raster, rect)| {
                *raster == target
                // SAFETY: The rectangle and candidate job remain live through the query.
                && !unsafe { touches(job, rect) }
            })
        };
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted diagnostic is a synchronous read-only query.
        let tracing = unsafe { (self.tracing)() };
        #[cfg(not(feature = "comparison"))]
        let tracing = crate::v3d::tracing();
        let trace = tracing.then_some(|writes, samples, untouched| {
            #[cfg(feature = "comparison")]
            // SAFETY: The trace receives only scalar values.
            unsafe {
                (self.trace)(dst.handle, writes, samples, untouched)
            }
            // Preserve the formatter's second check after testing the read set.
            #[cfg(not(feature = "comparison"))]
            if crate::v3d::tracing() {
                let event = crate::runtime::report::Report::<160>::new(format_args!(
                    "B{}/w{}/r{}/a{}",
                    dst.handle,
                    u8::from(writes),
                    u8::from(samples),
                    u8::from(untouched),
                ));
                crate::v3d::append_trace(event.text().to_bytes());
            }
        });
        order::passes(
            self.target,
            self.twin,
            dst,
            reads,
            reads_dst,
            untouched,
            trace,
        )
    }
}

#[cfg(not(feature = "comparison"))]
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
                home: self.open.cast(),
                batch: batch.cast(),
                size: size_of::<BatchStorage>(),
                buffers: state.buffers.cast(),
                count: state.count,
                twin: (*batch).twin_bo.handle,
                target: (*batch).dst.reference,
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

#[cfg(not(feature = "comparison"))]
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

#[cfg(feature = "comparison")]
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
    let incoming = Incoming {
        dst: view.dst,
        reads: view.reads,
        nreads: view.nreads,
        area: (!view.rect.is_null()).then_some((&view.raster, view.rect)),
    };
    order::switch(&mut Driver(native), dst, candidate, pixels, |target| {
        // SAFETY: The caller supplies the parked job when present, otherwise
        // the open job. The read queries run before either can be replaced.
        unsafe { view.passes(target, &incoming) }
    });
}

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the locked native state and synchronous callbacks per order.h.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_nowait(native: &Native) -> u64 {
    order::nowait(&mut Driver(native))
}

/// # Safety
/// Enter without g_lock. Supply a synchronous, non-reentrant flush operation
/// and a session with the compositor mutex and clock required by runtime.h.
unsafe fn timed_flush(session: &Session, caller: usize, work: impl FnOnce() -> bool) {
    // SAFETY: Start before acquiring the mutex to include any contention.
    let start = unsafe { session.now_ns() };
    // SAFETY: The operation returns after releasing all job borrows.
    let had_work = unsafe { session.locked(work) };
    // SAFETY: The native clock is valid on both sides of the lock.
    let elapsed = unsafe { session.now_ns() }.wrapping_sub(start);
    crate::v3d::record_flush(caller, elapsed, had_work);
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as flush.
// SAFETY: Unique order.h export for a full flush.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_flush(session: &Session, native: &Native, caller: usize) {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { flush(session, native, caller) }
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

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as try_flush_for.
// SAFETY: Unique order.h export for a selective flush.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_try_flush_for(
    session: &Session,
    native: &Native,
    caller: usize,
    handles: *const u32,
    count: u32,
    diagnostics: bool,
) -> bool {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { try_flush_for(session, native, caller, handles, count, diagnostics) }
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

#[cfg(feature = "comparison")]
/// # Safety
/// Supply locked native storage per order.h. On a held clear, provide
/// count readable, disjoint handles for this call. Null is valid at zero.
// SAFETY: Unique comparison export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_flush_for(
    native: &Native,
    handles: *const u32,
    count: u32,
) -> bool {
    // SAFETY: The fixture owns the locked controller and handle array.
    unsafe { flush_for(native, handles, count) }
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

#[cfg(feature = "comparison")]
/// # Safety
/// Supply locked native storage per order.h and a separate target key.
// SAFETY: Unique export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_clear(native: &Native, dst: Target) -> Clear {
    order::clear(&mut Driver(native), &dst)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply locked native storage per order.h and a separate target key.
// SAFETY: Unique scripted export matching order.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_take(native: &Native, dst: Target, held_matches: bool) -> bool {
    order::take(&mut Driver(native), &dst, held_matches)
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<Native>() == 8);
    assert!(offset_of!(Native, open) == 0 && offset_of!(Native, parked) == 8);
    assert!(offset_of!(Native, queue) == 16 && offset_of!(Native, held) == 24);
    assert!(offset_of!(Native, cache) == 32 && offset_of!(Native, load) == 40);
    assert!(offset_of!(Native, color) == 48);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Native, copy_job) == 72 && offset_of!(Native, save_clear) == 80);
        assert!(offset_of!(Native, finish) == 96);
        assert!(offset_of!(Native, begin_clear) == 88);
        assert!(offset_of!(Native, asynchronous) == 56 && offset_of!(Native, off) == 64);
        assert!(offset_of!(Native, wait) == 104 && size_of::<Native>() == 128);
        assert!(offset_of!(Native, clock) == 112 && offset_of!(Native, elapsed) == 120);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Native, pool) == 72 && offset_of!(Native, finish) == 80);
        assert!(offset_of!(Native, switches) == 56 && offset_of!(Native, read) == 64);
        assert!(size_of::<Native>() == 88);
    }
    #[cfg(feature = "comparison")]
    {
        assert!(align_of::<View>() == 8);
        assert!(offset_of!(View, home) == 0 && offset_of!(View, batch) == 8);
        assert!(offset_of!(View, size) == 16 && offset_of!(View, buffers) == 24);
        assert!(offset_of!(View, count) == 32 && offset_of!(View, twin) == 36);
        assert!(offset_of!(View, target) == 40);
        assert!(offset_of!(View, dst) == 48 && offset_of!(View, reads) == 56);
        assert!(offset_of!(View, nreads) == 64 && offset_of!(View, raster) == 68);
        assert!(offset_of!(View, rect) == 96);
        assert!(offset_of!(View, touches) == 104 && offset_of!(View, tracing) == 112);
        assert!(offset_of!(View, trace) == 120 && size_of::<View>() == 128);
    }
};
