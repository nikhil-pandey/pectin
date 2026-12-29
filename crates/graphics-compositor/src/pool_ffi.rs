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
use core::ffi::{CStr, c_char, c_void};
use core::ptr::null;

type Surface = *const c_void;

#[repr(C)]
struct Operations<'a> {
    order: &'a Native,
    displays: &'a Displays,
    target: unsafe extern "C" fn(Surface) -> Target,
    source: unsafe extern "C" fn(Surface) -> Source,
    #[cfg(feature = "comparison")]
    wait: unsafe extern "C" fn(i32),
    create: unsafe extern "C" fn(Surface, Raster, Option<&Scanout>, *const f32) -> bool,
    configure: unsafe extern "C" fn(bool, bool, bool),
    destroy: unsafe extern "C" fn(*const c_char),
    attach: unsafe extern "C" fn(*mut c_void, &mut u32) -> bool,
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

    fn source(&self) -> Source {
        // SAFETY: The destination is live and the held surface is locked.
        unsafe { (self.ops.source)(self.dst) }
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
        // SAFETY: Only the failed pooled job is retired. The diagnostic, if
        // present, is NUL-terminated and consumed before returning.
        unsafe { (self.ops.destroy)(fault.map_or(null(), CStr::as_ptr)) }
    }
}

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
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    let pool = Destination { ops, dst };
    pool::begin(&mut jobs, &pool, ops.displays, pool.target(), color)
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
    pool::join(&mut jobs, &pool, ops.displays, initialized, receipt, || {
        let mut draws = 0;
        // SAFETY: Both jobs are live and disjoint. The native operation
        // reports the part's draw count only after accepting it.
        unsafe { (ops.attach)(part, &mut draws) }.then_some(draws)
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
        assert!(offset_of!(Ops, destroy) == 48 && offset_of!(Ops, attach) == 56);
        assert!(size_of::<Ops>() == 64);
    }
};
