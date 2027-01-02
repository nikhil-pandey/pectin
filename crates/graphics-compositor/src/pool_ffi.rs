//! pool.h adapters. The caller holds g_lock across slot and attachment
//! operations. Inline BO wrappers stay at the same addresses until retirement.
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
use crate::{drawing_ffi::Source as ClientSurface, storage::Buffer};
use core::ffi::{CStr, c_void};
use core::ptr::from_ref;
use core::ptr::null;

type Surface = *const c_void;

#[repr(C)]
pub(crate) struct Operations<'a> {
    pub(crate) order: &'a Native,
    displays: *const Displays,
    pub(crate) held: *mut ClientSurface,
    pub(crate) saved: *mut ClientSurface,
    streams: &'a crate::storage_ffi::StreamStorage,
    dst: *mut Buffer,
    twin: *mut Buffer,
    foreign_count: *mut u32,
    blur: *mut u8,
}

impl Operations<'_> {
    /// # Safety
    /// The saved surface is active and belongs to this locked controller.
    pub(crate) unsafe fn held_matches(&self, target: &Target) -> bool {
        // SAFETY: Only project initialized layout from the active surface.
        unsafe { ClientSurface::target(self.held) == *target }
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
        // SAFETY: The active target's raster layout is initialized.
        unsafe { ClientSurface::target(self.dst.cast()) }
    }

    fn source(&self, _target: &Target) -> Source {
        // SAFETY: The active destination supplies generation and surface ID.
        // No mutable state borrow survives into the held-clear query.
        unsafe {
            let mut source = ClientSurface::pool_source(self.dst.cast());
            source.same_clear = self.ops.order.held_matches(_target);
            source
        }
    }

    fn wait(&self, slot: i32) {
        // SAFETY: The order controller supplied the current slot. No state
        // borrow survives the sequence wait or cache synchronization.
        unsafe { self.ops.order.wait_slot(slot) }
    }

    fn create(
        &self,
        target: &Target,
        raster: Raster,
        twin: Option<&Scanout>,
        clear: Option<&[f32; 4]>,
    ) -> bool {
        let ops = self.ops;
        let dst = self.dst.cast::<ClientSurface>();
        // SAFETY: This retired slot owns both stationary BO wrappers. The
        // destination is either client storage or the distinct held clear.
        // Preserve inactive bytes without borrowing the whole descriptor.
        // Only select the current slot after waiting for retirement.
        let pool = unsafe {
            ops.dst
                .write(ClientSurface::target_storage(dst).target(false));
            ops.twin.write_bytes(0, 1);
            dst.copy_to_nonoverlapping(ops.saved, 1);
            let slot = ops.streams.current();
            (&raw mut (*slot).pool).cast()
        };
        let color = crate::v3d::raster(
            ops.dst.cast(),
            target.offset,
            target.width,
            target.height,
            target.pitch,
            raster.format,
        );
        let mut second = twin.map(|display| {
            // SAFETY: The inline wrapper is still exclusive before job creation.
            unsafe { ops.twin.write(display.client.target(true)) };
            display.raster(ops.twin)
        });
        if raster.separate_alpha {
            second = Some(crate::v3d::raster(
                ops.dst.cast(),
                raster.alpha_offset,
                target.width,
                target.height,
                target.alpha_pitch,
                crate::v3d::R8_UINT,
            ));
        }
        // SAFETY: Locked pool.h supplies a retired slot and live device.
        // V3D copies the descriptors and clear, retaining only the BOs.
        unsafe {
            let finish = &*ops.order.finish;
            crate::v3d::begin_pooled(
                finish.device,
                finish.job,
                pool,
                &color,
                second.as_ref().map_or(null(), from_ref),
                if clear.is_some() { 2 } else { 1 },
                clear.map_or(null(), from_ref),
            )
        }
    }

    fn configure(&self, paired: bool, bbox: bool, tile_cover: bool) {
        // SAFETY: The initialized recording and its metadata are exclusive
        // until the order controller marks the recording active.
        unsafe {
            crate::v3d::configure_pooled((*self.ops.order.finish).job, paired, bbox, tile_cover);
            self.ops.foreign_count.write(0);
            self.ops.blur.write(0);
        }
    }

    fn destroy(&self, fault: Option<&CStr>) {
        // SAFETY: The failed recording is exclusive. Slot storage remains
        // owned by the pool. No state borrow survives into failure recovery.
        unsafe {
            let ops = &*self.ops.order.finish;
            crate::v3d::destroy_job(ops.job);
            if let Some(fault) = fault {
                ops.waits.recover(fault);
            }
        }
    }
}

/// # Safety
/// Supply locked pool.h operations and a live target. The part must be a
/// distinct, initialized V3D job available exclusively during attach. Per
/// mfws.h the caller maintains its BOs, storage and disjoint aligned receipt
/// until publication and completion, using acquire loads for the receipt.
pub(crate) unsafe fn join_part(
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
        // SAFETY: Both jobs are live and exclusive. The caller retains the
        // part and all its command and BO storage through completion.
        unsafe { crate::v3d::attach_job((*ops.order.finish).job, part) }
    })
}

/// # Safety
/// Supply locked pool.h operations and a live target for the entire call.
pub(crate) unsafe fn submit_others(ops: &Operations<'_>, dst: Surface) {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    pool::submit_others(&mut jobs, &Destination { ops, dst });
}

/// # Safety
/// Supply the initialized order.h controller under g_lock.
pub(crate) unsafe fn end_encoding(order: &Native) -> bool {
    // SAFETY: The caller grants exclusive access to this status snapshot.
    let mut jobs = unsafe { order.driver() };
    runtime::end_encoding(jobs.state().status())
}

const _: () = {
    use core::mem::offset_of;
    type Ops = Operations<'static>;
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, order) == 0 && offset_of!(Ops, displays) == 8);
    {
        assert!(offset_of!(Ops, held) == 16 && offset_of!(Ops, saved) == 24);
        assert!(offset_of!(Ops, streams) == 32 && offset_of!(Ops, dst) == 40);
        assert!(offset_of!(Ops, twin) == 48 && offset_of!(Ops, foreign_count) == 56);
        assert!(offset_of!(Ops, blur) == 64 && size_of::<Ops>() == 72);
    }
};
