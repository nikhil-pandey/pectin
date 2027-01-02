//! scanout.h adapters. Keep native surfaces opaque until a request selects
//! the active fields. All callbacks are synchronous under the compositor lock.
#![allow(
    unsafe_code,
    reason = "Borrow native scanout damage and call the locked V3D encoder"
)]

use crate::display::{self, Conversion, Displays, Output, Scanout, Target};
use crate::draw_plan::{Bindings, Room};
use crate::draw_plan_ffi::DrawJob;
use crate::drawing_ffi::Source;
use crate::geometry::Rect;
use crate::order_ffi::Native;
use crate::scanout::{self, Request};
use crate::storage::{self, Handle};
use crate::validation::presentation::Quad;
use core::ffi::c_void;

type Client = *const c_void;

impl Scanout {
    pub(crate) fn raster(&self, bo: *mut storage::Buffer) -> crate::v3d::Surface {
        crate::v3d::raster(
            bo.cast(),
            self.offset,
            self.width,
            self.height,
            self.pitch,
            crate::v3d::BGRA8_UNORM,
        )
    }
}

#[repr(C)]
pub(crate) struct Operations<'a> {
    order: &'a Native,
    pub(crate) displays: *mut Displays,
    job: &'a DrawJob,
    pipelines: &'a crate::pipeline_ffi::Pipelines,
    twin: *mut crate::storage::Buffer,
    second: *const bool,
}

impl Operations<'_> {
    /// # Safety
    /// Hold g_lock with the active job restored from parking if needed.
    unsafe fn output(&self) -> Output {
        // SAFETY: The active job supplies these initialized status fields.
        unsafe {
            Output {
                handle: (*self.twin).handle,
                draws: (*self.order.open).record.progress.draws,
                second: *self.second,
                stored: *self.job.active.second_store,
                copy: *self.job.active.copy,
            }
        }
    }
}

// Constructed only by the two entry points below, for one locked call.
struct Call<'a> {
    ops: &'a Operations<'a>,
    source: Client,
    rects: *const Rect,
    count: i32,
}

impl Request for Call<'_> {
    fn output(&self) -> Output {
        // SAFETY: The active job supplies an initialized output descriptor.
        unsafe { self.ops.output() }
    }

    fn target(&self) -> Target {
        // SAFETY: An in-job request provides the source raster layout.
        unsafe { Source::target(self.source.cast()) }
    }

    fn damage(&self, out: &mut [Rect]) -> bool {
        // SAFETY: The caller lends the initialized list once coverage is needed.
        unsafe { crate::damage_ffi::copy_scanout(self.rects, self.count, out) }
    }

    fn begin(&self) -> bool {
        // SAFETY: The standalone copy starts with a live source and releases
        // all state borrows before acquiring the recording slot.
        unsafe { self.ops.order.begin(self.source, None) }
    }

    fn copy(&self, display: &Scanout, damage: &[Rect], standalone: bool) -> bool {
        // SAFETY: The exclusive recording owns its inline wrapper. Only this
        // stationary BO address survives the copy, never the local descriptor
        // or the borrowed list of layout-checked mf_rect records.
        unsafe {
            self.ops.twin.write(display.client.target(true));
            let copy = display.raster(self.ops.twin);
            crate::v3d::copy_scanout(
                self.ops.job.active.job,
                &copy,
                damage.as_ptr().cast(),
                damage.len() as u32,
                standalone,
            )
        }
    }

    fn conversion(&self, room: Room) -> Conversion {
        // SAFETY: The locked source job remains active through this query.
        unsafe { self.ops.job.check(room, display::conversion) }
    }

    fn pipeline(&self, key: u64) -> Handle {
        // SAFETY: The caller holds the compositor lock, with both cache
        // tables available for the dedicated scanout pipeline.
        unsafe { self.ops.pipelines.lookup(key) }
    }

    fn encode(&self, bindings: &Bindings, quad: &Quad) -> bool {
        // SAFETY: Admission reserved six vertices in this slot. The mapped
        // write ends before V3D consumes the full-screen conversion record.
        unsafe {
            let dst = crate::storage_ffi::mapped(bindings.vertex, bindings.vertex_offset);
            core::ptr::copy_nonoverlapping(
                core::ptr::from_ref(quad).cast(),
                dst,
                size_of::<Quad>(),
            );
            self.ops.job.encode(self.ops.order, bindings, None, |_| {})
        }
    }

    fn store(&self, damage: &[Rect]) {
        // SAFETY: The exclusive conversion job owns its second target.
        // display.h verifies the borrowed damage list's mf_rect layout.
        unsafe {
            crate::v3d::store_scanout(
                self.ops.job.active.job,
                damage.as_ptr().cast(),
                damage.len() as u32,
            )
        }
    }

    fn destroy(&self, reset_twin: bool) {
        // SAFETY: No recording borrow survives. Only a failed standalone
        // copy clears its exclusive inline wrapper, including its padding.
        unsafe {
            if reset_twin {
                self.ops.twin.write_bytes(0, 1);
            }
            crate::v3d::destroy_job(self.ops.job.active.job);
        }
    }
}

/// # Safety
/// Hold g_lock, supply scanout.h operations and lend the initialized display
/// table exclusively. Keep the display live while detach drains affected jobs.
pub(crate) unsafe fn detach_scanout(ops: &Operations<'_>, initialized: bool, handle: u32) {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    scanout::detach(&mut jobs, initialized, handle, || {
        // SAFETY: The open job is active after any parked job restoration.
        unsafe { ops.output() }
    });
    // SAFETY: No callback is running and no other table borrow survives.
    unsafe { (*ops.displays).forget(handle) }
}

/// # Safety
/// Hold g_lock and supply scanout.h operations. The two surfaces remain live
/// for the call. For accepted damage, supply count readable int[4] entries
/// disjoint from the order controller and the display table.
pub(crate) unsafe fn copy_scanout(
    ops: &Operations<'_>,
    initialized: bool,
    source: Client,
    display: Client,
    rects: *const Rect,
    count: i32,
) -> bool {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    let call = Call {
        ops,
        source,
        rects,
        count,
    };
    scanout::copy_tiles(
        &mut jobs,
        &call,
        initialized,
        count,
        // SAFETY: Neither surface needs storage bounds for tile-copy validation.
        || unsafe {
            (
                Source::display_fields(source.cast()),
                Source::display_fields(display.cast()),
            )
        },
        // SAFETY: Only an accepted display supplies storage for the copy.
        || unsafe { Source::scanout(display.cast()) },
    )
}

/// # Safety
/// Hold g_lock and supply scanout.h operations, a live source raster and an
/// initialized, read-only display table. For accepted damage, supply count
/// readable int[4] entries disjoint from native job state.
pub(crate) unsafe fn present_scanout(
    ops: &Operations<'_>,
    initialized: bool,
    source: Client,
    handle: u32,
    rects: *const Rect,
    count: i32,
) -> bool {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    // SAFETY: No callbacks in scanout.h change the pairing table.
    let displays = unsafe { &*ops.displays };
    let call = Call {
        ops,
        source,
        rects,
        count,
    };
    scanout::present(&mut jobs, &call, displays, initialized, handle, count)
}

const _: () = {
    use core::mem::offset_of;
    type Ops = Operations<'static>;
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, order) == 0 && offset_of!(Ops, displays) == 8);
    {
        assert!(offset_of!(Ops, job) == 16 && offset_of!(Ops, pipelines) == 24);
        assert!(offset_of!(Ops, twin) == 32 && offset_of!(Ops, second) == 40);
        assert!(size_of::<Ops>() == 48);
    }
};
