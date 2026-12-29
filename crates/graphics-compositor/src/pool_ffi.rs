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
#[cfg(not(feature = "comparison"))]
use crate::{drawing_ffi::Source as ClientSurface, storage::Buffer};
#[cfg(feature = "comparison")]
use core::ffi::c_char;
use core::ffi::{CStr, c_void};
#[cfg(not(feature = "comparison"))]
use core::ptr::from_ref;
use core::ptr::null;

type Surface = *const c_void;

#[repr(C)]
pub(crate) struct Operations<'a> {
    pub(crate) order: &'a Native,
    displays: *const Displays,
    #[cfg(feature = "comparison")]
    target: unsafe extern "C" fn(Surface) -> Target,
    #[cfg(feature = "comparison")]
    source: unsafe extern "C" fn(Surface) -> Source,
    #[cfg(feature = "comparison")]
    wait: unsafe extern "C" fn(i32),
    #[cfg(feature = "comparison")]
    create: unsafe extern "C" fn(Surface, Raster, Option<&Scanout>, *const f32) -> bool,
    #[cfg(feature = "comparison")]
    configure: unsafe extern "C" fn(bool, bool, bool),
    #[cfg(feature = "comparison")]
    destroy: unsafe extern "C" fn(*const c_char),
    #[cfg(feature = "comparison")]
    attach: unsafe extern "C" fn(*mut c_void, &mut u32) -> bool,
    #[cfg(not(feature = "comparison"))]
    pub(crate) held: *mut ClientSurface,
    #[cfg(not(feature = "comparison"))]
    pub(crate) saved: *mut ClientSurface,
    #[cfg(not(feature = "comparison"))]
    streams: &'a crate::storage_ffi::StreamStorage,
    #[cfg(not(feature = "comparison"))]
    dst: *mut Buffer,
    #[cfg(not(feature = "comparison"))]
    twin: *mut Buffer,
    #[cfg(not(feature = "comparison"))]
    foreign_count: *mut u32,
    #[cfg(not(feature = "comparison"))]
    blur: *mut u8,
}

impl Operations<'_> {
    #[cfg(not(feature = "comparison"))]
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
        #[cfg(feature = "comparison")]
        // SAFETY: The caller supplies the script with a live native target.
        unsafe {
            (self.ops.target)(self.dst)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The active target's raster layout is initialized.
        unsafe {
            ClientSurface::target(self.dst.cast())
        }
    }

    fn source(&self, _target: &Target) -> Source {
        #[cfg(feature = "comparison")]
        // SAFETY: The destination is live and the held surface is locked.
        unsafe {
            (self.ops.source)(self.dst)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The active destination supplies generation and surface ID.
        // No mutable state borrow survives into the held-clear query.
        unsafe {
            let mut source = ClientSurface::pool_source(self.dst.cast());
            source.same_clear = self.ops.order.held_matches(_target);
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

    #[cfg(feature = "comparison")]
    fn create(
        &self,
        _: &Target,
        raster: Raster,
        twin: Option<&Scanout>,
        clear: Option<&[f32; 4]>,
    ) -> bool {
        let color = clear.map_or(null(), |rgba| rgba.as_ptr());
        // SAFETY: The selected pool slot has retired. Native code copies
        // surface and color data before returning and holds no Rust pointer.
        unsafe { (self.ops.create)(self.dst, raster, twin, color) }
    }

    #[cfg(not(feature = "comparison"))]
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
        #[cfg(feature = "comparison")]
        // SAFETY: A successful create initialized the native recording job.
        unsafe {
            (self.ops.configure)(paired, bbox, tile_cover)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The initialized recording and its metadata are exclusive
        // until the order controller marks the recording active.
        unsafe {
            crate::v3d::configure_pooled((*self.ops.order.finish).job, paired, bbox, tile_cover);
            self.ops.foreign_count.write(0);
            self.ops.blur.write(0);
        }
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
/// The native comparison supplies live, disjoint descriptors, an exclusive
/// job and idle pool, and retains both targets' BOs through completion.
// SAFETY: This workload excludes the separate V3D job comparison.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_begin_pooled_mrt(
    device: *mut c_void,
    job: *mut c_void,
    pool: *mut c_void,
    color: *const crate::v3d::Surface,
    second: *const crate::v3d::Surface,
    load: u32,
    clear: *const [f32; 4],
) -> bool {
    // SAFETY: The fixture grants the native mfv3d.h borrows unchanged.
    unsafe { crate::v3d::begin_pooled(device, job, pool, color, second, load, clear) }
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

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as join_part.
// SAFETY: Unique definition matching pool.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_join_part(
    ops: &Operations<'_>,
    initialized: bool,
    dst: Surface,
    part: *mut c_void,
    receipt: Option<Receipt>,
) -> bool {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { join_part(ops, initialized, dst, part, receipt) }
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

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as submit_others.
// SAFETY: Unique definition matching pool.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_others(ops: &Operations<'_>, dst: Surface) {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { submit_others(ops, dst) }
}

/// # Safety
/// Supply locked pool.h operations and a live target for the entire call.
pub(crate) unsafe fn submit_others(ops: &Operations<'_>, dst: Surface) {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    pool::submit_others(&mut jobs, &Destination { ops, dst });
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as end_encoding.
// SAFETY: Unique definition matching pool.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_end_encoding(order: &Native) -> bool {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { end_encoding(order) }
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
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, target) == 16 && offset_of!(Ops, source) == 24);
        assert!(offset_of!(Ops, wait) == 32 && offset_of!(Ops, create) == 40);
        assert!(offset_of!(Ops, configure) == 48 && offset_of!(Ops, destroy) == 56);
        assert!(offset_of!(Ops, attach) == 64 && size_of::<Ops>() == 72);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, held) == 16 && offset_of!(Ops, saved) == 24);
        assert!(offset_of!(Ops, streams) == 32 && offset_of!(Ops, dst) == 40);
        assert!(offset_of!(Ops, twin) == 48 && offset_of!(Ops, foreign_count) == 56);
        assert!(offset_of!(Ops, blur) == 64 && size_of::<Ops>() == 72);
    }
};
