//! scanout.h adapters. Keep native surfaces opaque until a request selects
//! the active fields. All callbacks are synchronous under the compositor lock.
#![allow(
    unsafe_code,
    reason = "Borrow native scanout damage and call the locked V3D encoder"
)]

use crate::display::{self, Conversion, Displays, Output, Scanout, Target};
use crate::draw_plan::{Bindings, Room};
use crate::draw_plan_ffi::DrawJob;
#[cfg(not(feature = "comparison"))]
use crate::drawing_ffi::Source;
use crate::geometry::Rect;
use crate::order_ffi::Native;
use crate::scanout::{self, Request};
use crate::storage::Handle;
#[cfg(feature = "comparison")]
use crate::validation::Surface;
use crate::validation::presentation::Quad;
use core::ffi::c_void;

type Client = *const c_void;

#[repr(C)]
pub(crate) struct Operations<'a> {
    order: &'a Native,
    pub(crate) displays: *mut Displays,
    #[cfg(feature = "comparison")]
    output: unsafe extern "C" fn() -> Output,
    #[cfg(feature = "comparison")]
    fields: unsafe extern "C" fn(Client) -> Surface,
    #[cfg(feature = "comparison")]
    target: unsafe extern "C" fn(Client) -> Target,
    #[cfg(feature = "comparison")]
    scanout: unsafe extern "C" fn(Client) -> Scanout,
    #[cfg(feature = "comparison")]
    begin: unsafe extern "C" fn(Client) -> bool,
    #[cfg(feature = "comparison")]
    copy: unsafe extern "C" fn(&Scanout, *const Rect, u32, bool) -> bool,
    job: &'a DrawJob,
    #[cfg(feature = "comparison")]
    pipeline: unsafe extern "C" fn(u64) -> Handle,
    #[cfg(not(feature = "comparison"))]
    pipelines: &'a crate::pipeline_ffi::Pipelines,
    #[cfg(feature = "comparison")]
    encode: unsafe extern "C" fn(&Bindings, &Quad) -> bool,
    #[cfg(feature = "comparison")]
    store: unsafe extern "C" fn(*const Rect, u32),
    #[cfg(feature = "comparison")]
    destroy: unsafe extern "C" fn(bool),
    #[cfg(not(feature = "comparison"))]
    twin: *mut crate::storage::Buffer,
    #[cfg(not(feature = "comparison"))]
    second: *const bool,
}

impl Operations<'_> {
    /// # Safety
    /// Hold g_lock with the active job restored from parking if needed.
    unsafe fn output(&self) -> Output {
        #[cfg(feature = "comparison")]
        // SAFETY: The script exposes the active job's output state.
        unsafe {
            (self.output)()
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The active job supplies these initialized status fields.
        unsafe {
            Output {
                handle: (*self.twin).handle,
                draws: (*self.order.open).record.progress.draws,
                second: *self.second,
                stored: *self.job.second_store,
                copy: *self.job.copy,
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
        #[cfg(feature = "comparison")]
        // SAFETY: The script retains the source layout through presentation.
        unsafe {
            (self.ops.target)(self.source)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: An in-job request provides the source raster layout.
        unsafe {
            Source::target(self.source.cast())
        }
    }

    fn damage(&self, out: &mut [Rect]) -> bool {
        if self.count <= 0
            || out.len() != self.count as usize
            || self.rects.is_null()
            || !self.rects.is_aligned()
        {
            return false;
        }
        // SAFETY: scanout.h supplies this many initialized int[4] entries
        // once an operation needs coverage. display.h verifies the layout.
        // Copy before a callback can modify the job or the client storage.
        let rects = unsafe { core::slice::from_raw_parts(self.rects, out.len()) };
        out.copy_from_slice(rects);
        true
    }

    fn begin(&self) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: The validated source stays live throughout the scripted begin.
        unsafe {
            (self.ops.begin)(self.source)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The standalone copy starts with a live source and releases
        // all state borrows before acquiring the recording slot.
        unsafe {
            self.ops.order.begin(self.source, None)
        }
    }

    fn copy(&self, display: &Scanout, damage: &[Rect], standalone: bool) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: The native copy sees a valid scanout and bounded rectangle
        // list and retains neither pointer in the recorded job.
        unsafe {
            (self.ops.copy)(display, damage.as_ptr(), damage.len() as u32, standalone)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The exclusive recording owns its inline wrapper. Only this
        // stationary BO address survives the copy, never the local descriptor
        // or the borrowed list of layout-checked mf_rect records.
        unsafe {
            self.ops.twin.write(display.client.target(true));
            let copy = display.raster(self.ops.twin);
            crate::v3d::copy_scanout(
                self.ops.job.job,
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
        #[cfg(feature = "comparison")]
        // SAFETY: A prior room check selected the dedicated copy key.
        unsafe {
            (self.ops.pipeline)(key)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The caller holds the compositor lock, with both cache
        // tables available for the dedicated scanout pipeline.
        unsafe {
            self.ops.pipelines.lookup(key)
        }
    }

    fn encode(&self, bindings: &Bindings, quad: &Quad) -> bool {
        #[cfg(feature = "comparison")]
        // SAFETY: The bindings name admitted streams and a compiled pipeline.
        // The native encoder copies all six vertices and retains no Rust data.
        unsafe {
            (self.ops.encode)(bindings, quad)
        }
        #[cfg(not(feature = "comparison"))]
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
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted store consumes the bounded list synchronously.
        unsafe {
            (self.ops.store)(damage.as_ptr(), damage.len() as u32)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The exclusive conversion job owns its second target.
        // display.h verifies the borrowed damage list's mf_rect layout.
        unsafe {
            crate::v3d::store_scanout(
                self.ops.job.job,
                damage.as_ptr().cast(),
                damage.len() as u32,
            )
        }
    }

    fn destroy(&self, reset_twin: bool) {
        #[cfg(feature = "comparison")]
        // SAFETY: Only a failed, inactive native job is destroyed.
        unsafe {
            (self.ops.destroy)(reset_twin)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: No recording borrow survives. Only a failed standalone
        // copy clears its exclusive inline wrapper, including its padding.
        unsafe {
            if reset_twin {
                self.ops.twin.write_bytes(0, 1);
            }
            crate::v3d::destroy_job(self.ops.job.job);
        }
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply a live job, borrowed copy surface and count damage rectangles.
/// The fixture retains the copy BO through completion.
// SAFETY: This workload excludes the separate V3D job comparison.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_copy(
    job: *mut c_void,
    copy: *const crate::v3d::Surface,
    rects: *const c_void,
    count: u32,
) -> bool {
    // SAFETY: The native comparison lends this exclusive recording.
    unsafe { crate::v3d::copy_scanout(job, copy, rects, count, false) }
}

#[cfg(feature = "comparison")]
/// # Safety
/// As for mf_job_copy, with an empty job that loads the first target.
// SAFETY: This workload excludes the separate V3D job comparison.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_job_copy_only(
    job: *mut c_void,
    copy: *const crate::v3d::Surface,
    rects: *const c_void,
    count: u32,
) -> bool {
    // SAFETY: The native comparison lends this exclusive recording.
    unsafe { crate::v3d::copy_scanout(job, copy, rects, count, true) }
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as detach_scanout.
// SAFETY: Unique definition matching scanout.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_detach_scanout(ops: &Operations<'_>, initialized: bool, handle: u32) {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { detach_scanout(ops, initialized, handle) }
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

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as copy_scanout.
// SAFETY: Unique definition matching scanout.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_copy_scanout(
    ops: &Operations<'_>,
    initialized: bool,
    source: Client,
    display: Client,
    rects: *const Rect,
    count: i32,
) -> bool {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { copy_scanout(ops, initialized, source, display, rects, count) }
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
        #[cfg(feature = "comparison")]
        // SAFETY: Both surfaces belong to this standalone request and are live.
        || unsafe { ((ops.fields)(source), (ops.fields)(display)) },
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Neither surface needs storage bounds for tile-copy validation.
        || unsafe {
            (
                Source::display_fields(source.cast()),
                Source::display_fields(display.cast()),
            )
        },
        #[cfg(feature = "comparison")]
        // SAFETY: The accepted display supplies storage for the standalone copy.
        || unsafe { (ops.scanout)(display) },
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Only an accepted display supplies storage for the copy.
        || unsafe { Source::scanout(display.cast()) },
    )
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture must satisfy the same lock and storage contract as present_scanout.
// SAFETY: Unique definition matching scanout.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_present_scanout(
    ops: &Operations<'_>,
    initialized: bool,
    source: Client,
    handle: u32,
    rects: *const Rect,
    count: i32,
) -> bool {
    // SAFETY: The fixture supplies the original inputs synchronously.
    unsafe { present_scanout(ops, initialized, source, handle, rects, count) }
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
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, output) == 16 && offset_of!(Ops, fields) == 24);
        assert!(offset_of!(Ops, target) == 32 && offset_of!(Ops, scanout) == 40);
        assert!(offset_of!(Ops, begin) == 48 && offset_of!(Ops, copy) == 56);
        assert!(offset_of!(Ops, job) == 64 && offset_of!(Ops, pipeline) == 72);
        assert!(offset_of!(Ops, encode) == 80 && offset_of!(Ops, store) == 88);
        assert!(offset_of!(Ops, destroy) == 96 && size_of::<Ops>() == 104);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, job) == 16 && offset_of!(Ops, pipelines) == 24);
        assert!(offset_of!(Ops, twin) == 32 && offset_of!(Ops, second) == 40);
        assert!(size_of::<Ops>() == 48);
    }
};
