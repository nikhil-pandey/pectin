//! pool.h adapters. Retain opaque surface and job pointers on the native
//! side. The caller holds g_lock across all slot and attachment operations.
#![allow(
    unsafe_code,
    reason = "Synchronous native job operations and retained AIR receipts"
)]

use crate::display::{Displays, Scanout, Target};
use crate::order::Jobs;
use crate::order_ffi::Native;
use crate::pool::{self, Pool, Source};
use crate::recording::Receipt;
use crate::runtime;
use crate::storage::Raster;
#[cfg(feature = "comparison")]
use core::ffi::c_char;
use core::ffi::{CStr, c_void};
use core::ptr::null;

type Surface = *const c_void;

#[repr(C)]
pub(crate) struct Operations<'a> {
    order: &'a Native,
    displays: *const Displays,
    target: unsafe extern "C" fn(Surface) -> Target,
    source: unsafe extern "C" fn(Surface) -> Source,
    #[cfg(feature = "comparison")]
    wait: unsafe extern "C" fn(i32),
    create: unsafe extern "C" fn(Surface, Raster, Option<&Scanout>, *const f32) -> bool,
    configure: unsafe extern "C" fn(bool, bool, bool),
    #[cfg(feature = "comparison")]
    destroy: unsafe extern "C" fn(*const c_char),
    #[cfg(feature = "comparison")]
    attach: unsafe extern "C" fn(*mut c_void, &mut u32) -> bool,
    #[cfg(not(feature = "comparison"))]
    pub(crate) held: Surface,
}

impl Operations<'_> {
    #[cfg(not(feature = "comparison"))]
    /// # Safety
    /// The saved surface is active and belongs to this locked controller.
    pub(crate) unsafe fn held_matches(&self, target: &Target) -> bool {
        // SAFETY: Only project initialized layout from the active surface.
        unsafe { (self.target)(self.held) == *target }
    }

    /// # Safety
    /// Hold g_lock, lend the live destination and release all state borrows.
    /// The pairing table must remain read-only through nested clear replay.
    pub(crate) unsafe fn begin(&self, dst: Surface, color: Option<[f32; 4]>) -> bool {
        // SAFETY: The caller lends locked state between callbacks and the
        // display table stays immutable through all slot changes.
        let (mut jobs, displays) = unsafe { (self.order.driver(), &*self.displays) };
        let pool = Destination { ops: self, dst };
        pool::begin(&mut jobs, &pool, displays, pool.target(), color)
    }
}

// Created only for the locked call that owns this surface. The renderer
// copies active fields, never projecting unused client bytes into Rust.
struct Destination<'a> {
    ops: &'a Operations<'a>,
    dst: Surface,
}

impl Pool for Destination<'_> {
    fn target(&self) -> Target {
        // SAFETY: The caller supplies a live target with initialized raster fields.
        unsafe { (self.ops.target)(self.dst) }
    }

    fn source(&self, _target: &Target) -> Source {
        // SAFETY: The destination is live and the held surface is locked.
        let source = unsafe { (self.ops.source)(self.dst) };
        #[cfg(feature = "comparison")]
        return source;
        #[cfg(not(feature = "comparison"))]
        {
            let mut source = source;
            // SAFETY: No state borrow survives into this locked query.
            source.same_clear = unsafe { self.ops.order.held_matches(_target) };
            source
        }
    }

    fn wait(&self, slot: i32) {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted waiter borrows only the selected slot.
        unsafe {
            (self.ops.wait)(slot)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The order controller supplied the current slot. No state
        // borrow survives the sequence wait or cache synchronization.
        unsafe {
            self.ops.order.wait_slot(slot)
        }
    }

    fn create(&self, raster: Raster, twin: Option<&Scanout>, clear: Option<&[f32; 4]>) -> bool {
        let color = clear.map_or(null(), |rgba| rgba.as_ptr());
        // SAFETY: The selected pool slot has retired. Native code copies
        // surface and color data before returning and holds no Rust pointer.
        unsafe { (self.ops.create)(self.dst, raster, twin, color) }
    }

    fn configure(&self, paired: bool, bbox: bool, tile_cover: bool) {
        // SAFETY: A successful create initialized the native recording job.
        unsafe { (self.ops.configure)(paired, bbox, tile_cover) }
    }

    fn destroy(&self, fault: Option<&CStr>) {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted callback consumes the optional diagnostic.
        unsafe {
            (self.ops.destroy)(fault.map_or(null(), CStr::as_ptr))
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The failed recording is exclusive. Slot storage remains
        // owned by the pool. No state borrow survives into failure recovery.
        unsafe {
            let ops = &*self.ops.order.finish;
            crate::v3d::destroy_job(ops.job);
            if let Some(fault) = fault {
                ops.waits.recover(fault.as_ptr());
            }
        }
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Hold g_lock and supply pool.h operations and a live destination with its
/// active target fields initialized. A nonnull clear must point to four
/// initialized floats, possibly in the order controller's held clear.
// SAFETY: Unique definition matching pool.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_begin_pooled(
    ops: &Operations<'_>,
    dst: Surface,
    clear: *const [f32; 4],
) -> bool {
    let color = if clear.is_null() {
        None
    } else {
        // SAFETY: Copy before borrowing state. During replay this can be
        // the same color storage the order driver is about to borrow.
        Some(unsafe { clear.read() })
    };
    // SAFETY: The script grants locked access under the pool.h contract.
    unsafe { ops.begin(dst, color) }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply distinct, exclusive jobs and retain both sets of buffers and
/// command lists through completion, as required by mfv3d.h.
// SAFETY: The retained native attach_part uses the shared backend, which
// excludes the separate V3D job comparison's definition of this symbol.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_call(job: *mut c_void, part: *mut c_void) -> bool {
    // SAFETY: The comparison owns the jobs and their synchronization flags.
    unsafe { crate::v3d::attach_job(job, part) }.is_some()
}

/// # Safety
/// Supply locked pool.h operations and a live target. The part must be a
/// distinct, initialized V3D job available exclusively during attach. Per
/// mfws.h the caller maintains its BOs, storage and disjoint aligned receipt
/// until publication and completion, using acquire loads for the receipt.
// SAFETY: Unique definition matching pool.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_join_part(
    ops: &Operations<'_>,
    initialized: bool,
    dst: Surface,
    part: *mut c_void,
    receipt: Option<Receipt>,
) -> bool {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    let pool = Destination { ops, dst };
    // SAFETY: The pairing table remains read-only through any new pass.
    let displays = unsafe { &*ops.displays };
    pool::join(&mut jobs, &pool, displays, initialized, receipt, || {
        #[cfg(feature = "comparison")]
        {
            let mut draws = 0;
            // SAFETY: The script reports draws only after accepting the part.
            unsafe { (ops.attach)(part, &mut draws) }.then_some(draws)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Both jobs are live and exclusive. The caller retains the
        // part and all its command and BO storage through completion.
        unsafe {
            crate::v3d::attach_job((*ops.order.finish).job, part)
        }
    })
}

/// # Safety
/// Supply locked pool.h operations and a live target for the entire call.
// SAFETY: Unique definition matching pool.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_others(ops: &Operations<'_>, dst: Surface) {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    pool::submit_others(&mut jobs, &Destination { ops, dst });
}

/// # Safety
/// Supply the initialized order.h controller under g_lock.
// SAFETY: Unique definition matching pool.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_end_encoding(order: &Native) -> bool {
    // SAFETY: The caller grants exclusive access to this status snapshot.
    let mut jobs = unsafe { order.driver() };
    runtime::end_encoding(jobs.state().status())
}

const _: () = {
    use core::mem::offset_of;
    type Ops = Operations<'static>;
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, order) == 0 && offset_of!(Ops, displays) == 8);
    assert!(offset_of!(Ops, target) == 16 && offset_of!(Ops, source) == 24);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, wait) == 32 && offset_of!(Ops, create) == 40);
        assert!(offset_of!(Ops, configure) == 48 && offset_of!(Ops, destroy) == 56);
        assert!(offset_of!(Ops, attach) == 64 && size_of::<Ops>() == 72);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, create) == 32 && offset_of!(Ops, configure) == 40);
        assert!(offset_of!(Ops, held) == 48 && size_of::<Ops>() == 56);
    }
};
