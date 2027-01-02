//! WindowServer entries from mfws.h. The adapter owns an immutable table
//! for the process lifetime. Startup and availability probes and display
//! completion waits run outside g_lock. The lock protects queue mutations.
#![allow(
    unsafe_code,
    reason = "Native entry points borrow the global compositor and client storage"
)]

use crate::batch::SurfaceRef;
use crate::drawing_ffi::{self, DrawOps, Source};
use crate::geometry::Rect;
use crate::order_ffi::Native;
use crate::recording::Receipt;
#[cfg(any(native_window_test, native_shared_jobs))]
use crate::runtime_ffi;
use crate::{order, order_ffi, pool_ffi, scanout_ffi};
#[cfg(any(native_window_test, native_shared_jobs))]
use core::ffi::c_char;
use core::ffi::c_void;

#[repr(C)]
struct Context<'a> {
    draw: &'a DrawOps<'a>,
    pool: &'a pool_ffi::Operations<'a>,
    scanout: &'a scanout_ffi::Operations<'a>,
}

const _: () = {
    use core::mem::offset_of;
    type Entry = Context<'static>;
    assert!(size_of::<Entry>() == 24 && align_of::<Entry>() == 8);
    assert!(offset_of!(Entry, draw) == 0);
    assert!(offset_of!(Entry, pool) == 8 && offset_of!(Entry, scanout) == 16);
};

// SAFETY: compositor_abi.c defines this immutable table using the checked
// runtime.h layout. The adapter owns all of its pointees for process life.
unsafe extern "C" {
    static pectin_ws_context: Context<'static>;
}

fn context() -> &'static Context<'static> {
    // SAFETY: The table and its nested operation tables never change.
    // Mutable storage is reached only through raw pointers or atomics.
    unsafe { &pectin_ws_context }
}

#[cfg(any(native_shared_jobs, native_window_test))]
pub(crate) fn draw_ops() -> &'static DrawOps<'static> {
    context().draw
}

#[cfg(any(native_shared_jobs, native_window_test))]
pub(crate) fn flush_shared() {
    // SAFETY: The fixture enters unlocked. No native caller address is available.
    unsafe { flush(context(), 0) }
}

#[cfg(native_failure_test)]
// SAFETY: The graphics runner links this as the executable's sole entry point.
#[unsafe(export_name = "main")]
extern "C" fn compositor_failures() -> i32 {
    let ctx = context();
    // SAFETY: The new process owns an uninitialized compositor and has no
    // concurrent clients. Both native tables remain stationary for its life.
    unsafe { drawing_ffi::failure_test::run(ctx.draw, ctx.pool.order) };
    0
}

impl Context<'_> {
    /// # Safety
    /// Enter unlocked with the process-wide runtime.h tables. The operation
    /// must release all borrows before returning and cannot reenter the lock.
    unsafe fn submit<R: Default>(&self, work: impl FnOnce(&Native) -> R) -> R {
        // Submission checks the attempt flag before taking the mutex, even
        // when device initialization is still in progress on another thread.
        if !self.draw.setup.started() {
            return R::default();
        }
        // SAFETY: Only the locked operation can access the controller.
        unsafe { self.draw.session.locked(|| work(self.pool.order)) }
    }
}

/// # Safety
/// Enter without holding the compositor lock.
// SAFETY: Sole availability probe declared in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_enabled() -> i32 {
    // SAFETY: The probe takes the lock only when recovery is due.
    unsafe { context().draw.session.enabled() }.into()
}

/// # Safety
/// Enter unlocked with a live draw, including the diagnostic metadata for
/// both texture slots. Retain client buffers through completion.
// SAFETY: Sole batch draw entry declared in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_draw(connection: u32, draw: *const c_void) -> i32 {
    // SAFETY: A null sequence output leaves this draw in the shared batch.
    unsafe { drawing_ffi::submit(context().draw, connection, draw, core::ptr::null_mut()) }
}

/// # Safety
/// As for mfws_draw. A non-null sequence is an exclusive output for
/// the entire call, including any early decline.
// SAFETY: Sole standalone draw entry declared in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_draw_alone(
    connection: u32,
    draw: *const c_void,
    sequence: *mut u64,
) -> i32 {
    // SAFETY: The sequence output and live draw are disjoint.
    unsafe { drawing_ffi::submit(context().draw, connection, draw, sequence) }
}

/// # Safety
/// Enter unlocked. A nonempty surface lends its active fields and four
/// color components. Keep client buffers live until the GPU is finished.
// SAFETY: Sole clear entry declared in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_clear(connection: u32, dst: *const Source, rgba: *const [f32; 4]) -> i32 {
    // SAFETY: submit_clear validates both pointers before any client read.
    unsafe { drawing_ffi::submit_clear(context().draw, connection, dst, rgba) }.into()
}

#[cfg(any(native_window_test, native_shared_jobs))]
pub(crate) unsafe fn install(
    ops: *const c_void,
    backend: *mut c_void,
    log: *const c_char,
    directory: *const c_char,
) -> i32 {
    let ctx = context();
    // SAFETY: The replacement owns the device through installation.
    unsafe {
        ctx.draw
            .session
            .locked(|| runtime_ffi::install_backend(ctx.draw.setup, ops, backend, log, directory))
    }
    .into()
}

/// # Safety
/// Enter unlocked with a client write notification.
// SAFETY: Sole production write entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_wrote(handle: u32, generation: u64) {
    // SAFETY: Pass the native caller's borrowing and locking contract through.
    unsafe { wrote(handle, generation) }
}

pub(crate) unsafe fn wrote(handle: u32, generation: u64) {
    let ctx = context();
    // SAFETY: Borrow the live recording exclusively for this update.
    unsafe {
        ctx.draw
            .session
            .locked(|| (*ctx.pool.order.open).record.wrote(handle, generation))
    }
}

/// # Safety
/// Enter unlocked with the two active descriptors. Keep the display BO
/// live through detachment or replacement when the pair is accepted.
// SAFETY: Sole production pairing entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_onepass_pair(src: *const Source, bgra: *const Source) {
    // SAFETY: Pass the native caller's borrowing and locking contract through.
    unsafe { pair(src, bgra) }
}

pub(crate) unsafe fn pair(src: *const Source, bgra: *const Source) {
    let ctx = context();
    // SAFETY: Only borrow the display table after acquiring the mutex.
    unsafe {
        ctx.draw
            .session
            .locked(|| drawing_ffi::attach_scanout(&mut *ctx.scanout.displays, src, bgra))
    }
}

/// # Safety
/// Enter unlocked. Retain the display until the affected jobs drain.
// SAFETY: Sole production detachment entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_onepass_forget(handle: u32) {
    // SAFETY: Pass the native caller's borrowing and locking contract through.
    unsafe { forget(handle) }
}

pub(crate) unsafe fn forget(handle: u32) {
    let ctx = context();
    // SAFETY: Detach always removes the pair, including before startup.
    unsafe {
        ctx.draw
            .session
            .locked(|| scanout_ffi::detach_scanout(ctx.scanout, ctx.draw.setup.started(), handle))
    }
}

/// # Safety
/// Enter unlocked with live source and display descriptors. Supply count
/// readable, disjoint damage rectangles when the copy requires coverage.
// SAFETY: Sole production copy entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_copy_tiles(
    src: *const c_void,
    bgra: *const c_void,
    rects: *const Rect,
    count: i32,
) -> i32 {
    // SAFETY: The caller supplies the borrowed client records through the locked operation.
    unsafe { copy_tiles(src, bgra, rects, count) }
}

pub(crate) unsafe fn copy_tiles(
    src: *const c_void,
    bgra: *const c_void,
    rects: *const Rect,
    count: i32,
) -> i32 {
    let ctx = context();
    // SAFETY: Both scanout operations sample startup only after locking.
    unsafe {
        ctx.draw.session.locked(|| {
            scanout_ffi::copy_scanout(
                ctx.scanout,
                ctx.draw.setup.started(),
                src,
                bgra,
                rects,
                count,
            )
        })
    }
    .into()
}

/// # Safety
/// Enter unlocked with a live source and display handle. Lend count
/// disjoint damage rectangles through any coverage query.
// SAFETY: Sole production presentation entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_onepass(
    src: *const c_void,
    handle: u32,
    rects: *const Rect,
    count: i32,
) -> i32 {
    // SAFETY: Pass the native caller's borrowing and locking contract through.
    unsafe { present(src, handle, rects, count) }
}

pub(crate) unsafe fn present(
    src: *const c_void,
    handle: u32,
    rects: *const Rect,
    count: i32,
) -> i32 {
    let ctx = context();
    // SAFETY: The mutex protects the pairing table through the last lookup.
    unsafe {
        ctx.draw.session.locked(|| {
            scanout_ffi::present_scanout(
                ctx.scanout,
                ctx.draw.setup.started(),
                src,
                handle,
                rects,
                count,
            )
        })
    }
    .into()
}

/// # Safety
/// Enter unlocked. A non-null surface lends its handle and, for a nonzero
/// handle, the complete target layout through the locked clear query.
// SAFETY: Sole production clear query in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_take_clear(dst: *const Source) -> i32 {
    // SAFETY: The caller supplies the borrowed client records through the locked operation.
    unsafe { take_clear(dst) }
}

pub(crate) unsafe fn take_clear(dst: *const Source) -> i32 {
    let ctx = context();
    // SAFETY: The handle is the only client field read before acquiring g_lock.
    if !ctx.draw.setup.started() || dst.is_null() || unsafe { (*dst).reference.handle } == 0 {
        return 0;
    }
    // SAFETY: The lock protects both recordings and the held surface.
    unsafe {
        ctx.draw.session.locked(|| {
            let native = ctx.pool.order;
            let target = Source::target(dst);
            let matches = native.held_matches(&target);
            order::take(&mut native.driver(), &target, matches)
        })
    }
    .into()
}

/// Add a pass to the compositor's open recording.
///
/// # Safety
/// Enter without the compositor lock. Lend a live mfws_surface and a
/// distinct initialized job. Keep the job, its BOs and its aligned receipt
/// stationary through completion. Acquire the published receipt atomically.
pub unsafe fn join(dst: *const c_void, part: *mut c_void, receipt: *mut u64) -> bool {
    let ctx = context();
    let receipt = Receipt::new(receipt);
    // SAFETY: The caller grants exclusive job access during attachment.
    unsafe {
        ctx.draw
            .session
            .locked(|| pool_ffi::join_part(ctx.pool, ctx.draw.setup.started(), dst, part, receipt))
    }
}

/// # Safety
/// Enter unlocked.
// SAFETY: Sole production endEncoding entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_submit_async() -> i32 {
    end_encoding()
}

pub(crate) fn end_encoding() -> i32 {
    let ctx = context();
    // SAFETY: Only the locked controller inspects pending or open work.
    unsafe { ctx.submit(|native| pool_ffi::end_encoding(native)) }.into()
}

/// # Safety
/// Enter unlocked and retain submitted BOs.
// SAFETY: Sole production asynchronous submission entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_submit_nowait() -> u64 {
    let ctx = context();
    // SAFETY: The controller has exclusive access through submission.
    unsafe { ctx.submit(|native| order::nowait(&mut native.driver())) }
}

/// # Safety
/// Enter without g_lock. Retain the submitted BOs and their IOKit backend
/// through completion. A non-null fault must be an exclusive writable u32
/// separate from the client and other active waits.
// SAFETY: Sole display completion entry declared by graphics/metal/device.m.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_wait_job(sequence: u64, fault: *mut u32) -> i32 {
    // SAFETY: The backend pointer is stable after setup, including while
    // drawing and display completion execute on separate threads.
    let client = unsafe { *(*context().pool.order.finish).client };
    // SAFETY: This submission retains the client and its buffers.
    let result = unsafe { crate::v3d::wait_seqno(client, sequence) };
    if !fault.is_null() {
        // SAFETY: The caller lends its own output. Success reports PECTIN_FAULT_NONE.
        unsafe { fault.write(result.err().unwrap_or(0)) };
    }
    result.is_ok().into()
}

/// Send the open recording to the GPU without waiting for it.
///
/// # Safety
/// Enter without the compositor lock and retain submitted BOs and any
/// shared render-pass receipts until completion.
pub unsafe fn submit() {
    let ctx = context();
    // SAFETY: The controller has exclusive access through submission.
    unsafe {
        ctx.submit(|native| {
            order::submit(&mut native.driver(), order::SUBMIT);
        })
    }
}

/// # Safety
/// Same as submit.
// SAFETY: Sole production submission entry in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_submit() {
    // SAFETY: The native caller retains all submitted storage.
    unsafe { submit() }
}

/// Keep the target's recording open while submitting other work.
///
/// # Safety
/// Enter unlocked with a live renderable mfws_surface for this call.
pub unsafe fn submit_others(dst: *const c_void) {
    let ctx = context();
    // SAFETY: No target fields are projected until the locked query.
    unsafe { ctx.submit(|_| pool_ffi::submit_others(ctx.pool, dst)) }
}

/// Submit work that must precede the incoming draw.
///
/// # Safety
/// Enter without the compositor lock. Retain the submitted BOs through
/// completion and keep the read list valid for the duration of the call.
pub unsafe fn submit_before(dst: SurfaceRef, pixels: u64, reads: &[SurfaceRef]) {
    let ctx = context();
    // SAFETY: The slice outlives the query and submission under g_lock.
    unsafe {
        ctx.submit(|native| {
            order_ffi::submit_before(native, dst, pixels, reads.as_ptr(), reads.len() as u32)
        })
    }
}

/// # Safety
/// Enter unlocked with a native caller address used only for timing.
// SAFETY: Sole production full flush entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_flush(ctx: &Context<'_>, caller: usize) {
    // SAFETY: Pass the native caller's borrowing and locking contract through.
    unsafe { flush(ctx, caller) }
}

unsafe fn flush(ctx: &Context<'_>, caller: usize) {
    if ctx.draw.setup.started() {
        // SAFETY: Timing starts before the flush acquires g_lock.
        unsafe { order_ffi::flush(ctx.draw.session, ctx.pool.order, caller) }
    }
}

/// # Safety
/// Enter unlocked with a native caller address and count readable handles
/// for any held-clear query. A null pointer is allowed for an empty list.
// SAFETY: Sole production selective flush entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_try_flush_for(
    ctx: &Context<'_>,
    caller: usize,
    handles: *const u32,
    count: u32,
    diagnostics: bool,
) -> bool {
    // Return false only for the diagnostic fallback that recaptures the
    // native caller. A pre-startup request completes without taking a lock.
    if !ctx.draw.setup.started() {
        return true;
    }
    // SAFETY: Each timed or diagnostic section acquires its own lock.
    unsafe {
        order_ffi::try_flush_for(
            ctx.draw.session,
            ctx.pool.order,
            caller,
            handles,
            count,
            diagnostics,
        )
    }
}
