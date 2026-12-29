//! scanout.h adapters. Keep native surfaces opaque until a request selects
//! the active fields. All callbacks are synchronous under the compositor lock.
#![allow(
    unsafe_code,
    reason = "Borrow native scanout damage and call the locked V3D encoder"
)]

use crate::display::{self, Conversion, Displays, Output, Scanout, Target};
use crate::draw_plan::{Bindings, Room};
use crate::draw_plan_ffi::DrawJob;
use crate::geometry::Rect;
use crate::order_ffi::Native;
use crate::scanout::{self, Request};
use crate::storage::Handle;
use crate::validation::Surface;
use crate::validation::presentation::Quad;
use core::ffi::c_void;

type Client = *const c_void;

#[repr(C)]
struct Operations<'a> {
    order: &'a Native,
    displays: *mut Displays,
    output: unsafe extern "C" fn() -> Output,
    fields: unsafe extern "C" fn(Client) -> Surface,
    target: unsafe extern "C" fn(Client) -> Target,
    scanout: unsafe extern "C" fn(Client) -> Scanout,
    #[cfg(feature = "comparison")]
    begin: unsafe extern "C" fn(Client) -> bool,
    copy: unsafe extern "C" fn(&Scanout, *const Rect, u32, bool) -> bool,
    job: &'a DrawJob,
    pipeline: unsafe extern "C" fn(u64) -> Handle,
    encode: unsafe extern "C" fn(&Bindings, &Quad) -> bool,
    store: unsafe extern "C" fn(*const Rect, u32),
    destroy: unsafe extern "C" fn(bool),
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
        unsafe { (self.ops.output)() }
    }

    fn target(&self) -> Target {
        // SAFETY: An in-job request provides the source raster layout.
        unsafe { (self.ops.target)(self.source) }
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
        // SAFETY: The native copy sees a valid scanout and bounded rectangle
        // list and retains neither pointer in the recorded job.
        unsafe { (self.ops.copy)(display, damage.as_ptr(), damage.len() as u32, standalone) }
    }

    fn conversion(&self, room: Room) -> Conversion {
        // SAFETY: The locked source job remains active through this query.
        unsafe { self.ops.job.check(room, display::conversion) }
    }

    fn pipeline(&self, key: u64) -> Handle {
        // SAFETY: A prior room check selected the dedicated copy key.
        unsafe { (self.ops.pipeline)(key) }
    }

    fn encode(&self, bindings: &Bindings, quad: &Quad) -> bool {
        // SAFETY: The bindings name admitted streams and a compiled pipeline.
        // The native encoder copies all six vertices and retains no Rust data.
        unsafe { (self.ops.encode)(bindings, quad) }
    }

    fn store(&self, damage: &[Rect]) {
        // SAFETY: The job now contains a conversion draw. Native tile
        // coverage consumes the bounded list before returning.
        unsafe { (self.ops.store)(damage.as_ptr(), damage.len() as u32) }
    }

    fn destroy(&self, reset_twin: bool) {
        // SAFETY: Only a failed, inactive native job is destroyed.
        unsafe { (self.ops.destroy)(reset_twin) }
    }
}

/// # Safety
/// Hold g_lock, supply scanout.h operations and lend the initialized display
/// table exclusively. Keep the display live while detach drains affected jobs.
// SAFETY: Unique definition matching scanout.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_detach_scanout(ops: &Operations<'_>, initialized: bool, handle: u32) {
    // SAFETY: The caller grants order.h access between native callbacks.
    let mut jobs = unsafe { ops.order.driver() };
    scanout::detach(&mut jobs, initialized, handle, || {
        // SAFETY: The open job is active after any parked job restoration.
        unsafe { (ops.output)() }
    });
    // SAFETY: No callback is running and no other table borrow survives.
    unsafe { (*ops.displays).forget(handle) }
}

/// # Safety
/// Hold g_lock and supply scanout.h operations. The two surfaces remain live
/// for the call. For accepted damage, supply count readable int[4] entries
/// disjoint from the order controller and the display table.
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
        // SAFETY: Both surfaces belong to this standalone request and are live.
        || unsafe { ((ops.fields)(source), (ops.fields)(display)) },
        // SAFETY: The accepted display supplies storage for the standalone copy.
        || unsafe { (ops.scanout)(display) },
    )
}

/// # Safety
/// Hold g_lock and supply scanout.h operations, a live source raster and an
/// initialized, read-only display table. For accepted damage, supply count
/// readable int[4] entries disjoint from native job state.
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
    assert!(offset_of!(Ops, output) == 16 && offset_of!(Ops, fields) == 24);
    assert!(offset_of!(Ops, target) == 32 && offset_of!(Ops, scanout) == 40);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, begin) == 48 && offset_of!(Ops, copy) == 56);
        assert!(offset_of!(Ops, job) == 64 && offset_of!(Ops, pipeline) == 72);
        assert!(offset_of!(Ops, encode) == 80 && offset_of!(Ops, store) == 88);
        assert!(offset_of!(Ops, destroy) == 96 && size_of::<Ops>() == 104);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, copy) == 48 && offset_of!(Ops, job) == 56);
        assert!(offset_of!(Ops, pipeline) == 64 && offset_of!(Ops, encode) == 72);
        assert!(offset_of!(Ops, store) == 80 && offset_of!(Ops, destroy) == 88);
        assert!(size_of::<Ops>() == 96);
    }
};
