//! Production WindowServer entries in runtime.h. The native adapter supplies
//! an immutable table at each call. Only the startup byte can be probed outside
//! g_lock. The lock protects the state behind the other pointers.
#![allow(
    unsafe_code,
    reason = "Native entry points borrow the global compositor and client storage"
)]

use crate::batch::SurfaceRef;
use crate::drawing_ffi::Source;
use crate::geometry::Rect;
use crate::order_ffi::Native;
use crate::recording::Receipt;
use crate::runtime_ffi::{Session, Setup};
use crate::{display_ffi, order, order_ffi, pool_ffi, runtime_ffi, scanout_ffi};
use core::ffi::{c_char, c_void};

#[repr(C)]
struct Context<'a> {
    session: &'a Session,
    setup: &'a Setup,
    pool: &'a pool_ffi::Operations<'a>,
    scanout: &'a scanout_ffi::Operations<'a>,
}

const _: () = {
    use core::mem::offset_of;
    type Entry = Context<'static>;
    assert!(size_of::<Entry>() == 32 && align_of::<Entry>() == 8);
    assert!(offset_of!(Entry, session) == 0 && offset_of!(Entry, setup) == 8);
    assert!(offset_of!(Entry, pool) == 16 && offset_of!(Entry, scanout) == 24);
};

impl Context<'_> {
    /// # Safety
    /// Enter unlocked with the process-wide runtime.h tables. The operation
    /// must release all borrows before returning and cannot reenter the lock.
    unsafe fn submit<R: Default>(&self, work: impl FnOnce(&Native) -> R) -> R {
        // Submission checks the attempt flag before taking the mutex, even
        // when device initialization is still in progress on another thread.
        if !self.setup.started() {
            return R::default();
        }
        // SAFETY: Only the locked operation can access the controller.
        unsafe { self.session.locked(|| work(self.pool.order)) }
    }
}

/// # Safety
/// Enter unlocked with the replacement backend and path lifetimes required
/// by install_backend. It must be safe to replace the device under g_lock.
// SAFETY: Sole production replacement entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_install_backend(
    ctx: &Context<'_>,
    ops: *const c_void,
    backend: *mut c_void,
    log: *const c_char,
    directory: *const c_char,
) -> bool {
    // SAFETY: The replacement owns the device through installation.
    unsafe {
        ctx.session
            .locked(|| runtime_ffi::install_backend(ctx.setup, ops, backend, log, directory))
    }
}

/// # Safety
/// Supply the unlocked runtime.h context and a client write notification.
// SAFETY: Sole production write entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_record_write(ctx: &Context<'_>, handle: u32, generation: u64) {
    // SAFETY: Borrow the live recording exclusively for this update.
    unsafe {
        ctx.session
            .locked(|| (*ctx.pool.order.open).record.wrote(handle, generation))
    }
}

/// # Safety
/// Enter unlocked with the two active descriptors. Keep the display BO
/// live through detachment or replacement when the pair is accepted.
// SAFETY: Sole production pairing entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_attach_scanout(
    ctx: &Context<'_>,
    src: *const Source,
    bgra: *const Source,
) {
    // SAFETY: Only borrow the display table after acquiring the mutex.
    unsafe {
        ctx.session
            .locked(|| display_ffi::attach_scanout(&mut *ctx.scanout.displays, src, bgra))
    }
}

/// # Safety
/// Enter unlocked. Retain the display until the affected jobs drain.
// SAFETY: Sole production detachment entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_detach_scanout(ctx: &Context<'_>, handle: u32) {
    // SAFETY: Detach always removes the pair, including before startup.
    unsafe {
        ctx.session
            .locked(|| scanout_ffi::detach_scanout(ctx.scanout, ctx.setup.started(), handle))
    }
}

/// # Safety
/// Enter unlocked with live source and display descriptors. Supply count
/// readable, disjoint damage rectangles when the copy requires coverage.
// SAFETY: Sole production copy entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_copy_scanout(
    ctx: &Context<'_>,
    src: *const c_void,
    bgra: *const c_void,
    rects: *const Rect,
    count: i32,
) -> bool {
    // SAFETY: Both scanout operations sample startup only after locking.
    unsafe {
        ctx.session.locked(|| {
            scanout_ffi::copy_scanout(ctx.scanout, ctx.setup.started(), src, bgra, rects, count)
        })
    }
}

/// # Safety
/// Enter unlocked with a live source and display handle. Lend count
/// disjoint damage rectangles through any coverage query.
// SAFETY: Sole production presentation entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_present_scanout(
    ctx: &Context<'_>,
    src: *const c_void,
    handle: u32,
    rects: *const Rect,
    count: i32,
) -> bool {
    // SAFETY: The mutex protects the pairing table through the last lookup.
    unsafe {
        ctx.session.locked(|| {
            scanout_ffi::present_scanout(
                ctx.scanout,
                ctx.setup.started(),
                src,
                handle,
                rects,
                count,
            )
        })
    }
}

/// # Safety
/// Enter unlocked. A non-null surface lends its handle and, for a nonzero
/// handle, the complete target layout through the locked clear query.
// SAFETY: Sole production clear query in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_take(ctx: &Context<'_>, dst: *const Source) -> bool {
    // SAFETY: The handle is the only client field read before acquiring g_lock.
    if !ctx.setup.started() || dst.is_null() || unsafe { (*dst).reference.handle } == 0 {
        return false;
    }
    // SAFETY: The lock protects both recordings and the held surface.
    unsafe {
        ctx.session.locked(|| {
            let native = ctx.pool.order;
            let target = Source::target(dst);
            let matches = native.held_matches(&target);
            order::take(&mut native.driver(), &target, matches)
        })
    }
}

/// # Safety
/// Enter unlocked with a live destination and a distinct initialized job.
/// Retain its BOs and aligned receipt through completion per mfws_call.
// SAFETY: Sole production render-pass attachment in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_join_part(
    ctx: &Context<'_>,
    dst: *const c_void,
    part: *mut c_void,
    receipt: Option<Receipt>,
) -> bool {
    // SAFETY: The caller grants exclusive job access during attachment.
    unsafe {
        ctx.session
            .locked(|| pool_ffi::join_part(ctx.pool, ctx.setup.started(), dst, part, receipt))
    }
}

/// # Safety
/// Enter unlocked with the runtime.h context.
// SAFETY: Sole production endEncoding entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_end_encoding(ctx: &Context<'_>) -> bool {
    // SAFETY: Only the locked controller inspects pending or open work.
    unsafe { ctx.submit(|native| pool_ffi::end_encoding(native)) }
}

/// # Safety
/// Enter unlocked with the runtime.h context and retain submitted BOs.
// SAFETY: Sole production asynchronous submission entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_nowait(ctx: &Context<'_>) -> u64 {
    // SAFETY: The controller has exclusive access through submission.
    unsafe { ctx.submit(|native| order::nowait(&mut native.driver())) }
}

/// # Safety
/// Enter unlocked with the runtime.h context and retain submitted BOs.
// SAFETY: Sole production submission entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_order_submit(ctx: &Context<'_>) {
    // SAFETY: The controller has exclusive access through submission.
    unsafe {
        ctx.submit(|native| {
            order::submit(&mut native.driver(), order::SUBMIT);
        })
    }
}

/// # Safety
/// Enter unlocked with a live renderable target.
// SAFETY: Sole production target-preserving submission entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_others(ctx: &Context<'_>, dst: *const c_void) {
    // SAFETY: No target fields are projected until the locked query.
    unsafe { ctx.submit(|_| pool_ffi::submit_others(ctx.pool, dst)) }
}

/// # Safety
/// Enter unlocked and lend count references through any read query.
/// A null pointer is allowed for an empty list.
// SAFETY: Sole production independent-work entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_before(
    ctx: &Context<'_>,
    dst: SurfaceRef,
    pixels: u64,
    reads: *const SurfaceRef,
    count: u32,
) {
    // SAFETY: Both the job query and any submission run under g_lock.
    unsafe { ctx.submit(|native| order_ffi::submit_before(native, dst, pixels, reads, count)) }
}

/// # Safety
/// Enter unlocked with a native caller address used only for timing.
// SAFETY: Sole production full flush entry in runtime.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_flush(ctx: &Context<'_>, caller: usize) {
    if ctx.setup.started() {
        // SAFETY: Timing starts before the flush acquires g_lock.
        unsafe { order_ffi::flush(ctx.session, ctx.pool.order, caller) }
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
    if !ctx.setup.started() {
        return true;
    }
    // SAFETY: Each timed or diagnostic section acquires its own lock.
    unsafe {
        order_ffi::try_flush_for(
            ctx.session,
            ctx.pool.order,
            caller,
            handles,
            count,
            diagnostics,
        )
    }
}
