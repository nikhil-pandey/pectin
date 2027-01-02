//! draw_plan.h ABI for the WindowServer compositor. Every borrow is scoped
//! to one planning operation under g_lock, ending before submission or reuse.
#![allow(
    unsafe_code,
    reason = "Native draw records and opaque mapped byte ranges"
)]

use crate::draw_job::ActiveJob;
use crate::draw_plan::{Bindings, Pixels, Plan, Record, Room, Sample};
use crate::stage::Raster;
use crate::storage::{Handle, StreamBuffers};
use core::ffi::c_void;
use core::mem::MaybeUninit;

// Borrow just the fields that the compositor needs. V3D checks the two
// command lists on the original job, including its failure flag.
#[repr(C)]
pub(crate) struct DrawJob {
    pub(crate) active: ActiveJob,
    streams: *const crate::storage_ffi::StreamStorage,
}

impl DrawJob {
    /// # Safety
    /// Supply the current initialized recording slot under g_lock.
    /// Release all queue and upload-pool borrows before the query.
    pub(crate) unsafe fn streams(&self) -> StreamBuffers {
        // SAFETY: The immutable table belongs to the locked active job.
        unsafe { (*self.streams).buffers() }
    }

    /// # Safety
    /// Hold g_lock with no outstanding state loans. Lend this controller's
    /// exclusive recording and admitted bindings, retaining all shader and
    /// BO storage through completion. The observer may hash the filled prefix
    /// but cannot alter the job or retain the temporary record.
    pub(crate) unsafe fn encode(
        &self,
        order: &crate::order_ffi::Native,
        bindings: &Bindings,
        raster: Option<&Raster>,
        observe: impl FnOnce(&Record),
    ) -> bool {
        let fill = |out: *mut c_void| {
            // SAFETY: V3D lends a completely zeroed mf_draw. Both crates
            // check its 1,008-byte prefix ending at write_disable.
            let record = unsafe { &mut *out.cast::<Record>() };
            record.write(bindings, raster);
            observe(record);
        };
        // SAFETY: The active recording owns both lists. The writer only
        // touches the 2D prefix and retains no reference to the temporary.
        if unsafe { crate::v3d::encode_draw(self.active.job, fill) } {
            return true;
        }
        // SAFETY: The failed draw has released the job. Return pending AIR
        // receipts before the caller closes and destroys the recording.
        unsafe { (*order.finish).waits.recover(c"draw encoding failed") };
        false
    }

    /// # Safety
    /// Hold g_lock and supply a snapshot of this recording. When active,
    /// the pointers name initialized fields of the same job. Its BO prefix
    /// stays live and unchanged until the check returns.
    pub(crate) unsafe fn check<T>(
        &self,
        room: Room,
        check: impl FnOnce(&Room, &[Handle]) -> T,
    ) -> T {
        let has_room = crate::v3d::has_room;
        // SAFETY: The same locked job supplies both the streams and command
        // lists. Both queries are synchronous and run only for an active job.
        unsafe {
            self.active.check(
                room,
                || self.streams(),
                |job, bcl, indirect| has_room(job, bcl, indirect),
                check,
            )
        }
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<DrawJob>() == 8);
    assert!(offset_of!(DrawJob, active) == 0);
    assert!(offset_of!(DrawJob, streams) == 48);
    assert!(size_of::<DrawJob>() == 56);
};

// Uploaded texels, unused vertex attributes and program tails can be
// unwritten. Keep their native byte reads behind this single callback.
pub(crate) type MappedMixer = unsafe extern "C" fn(u64, *const c_void, usize) -> u64;

#[repr(C)]
pub(crate) struct NativePixels {
    vertices: *const MaybeUninit<u8>,
    params: *const MaybeUninit<u8>,
    packed: [*const MaybeUninit<u8>; 2],
    sources: [Sample; 2],
}

impl NativePixels {
    /// # Safety
    /// Lend the emitted ranges and their live bindings for this draw.
    /// Every bound CPU upload must retain its admitted packed mapping.
    pub(crate) unsafe fn emitted(
        vertices: *const crate::geometry::Vertex,
        params: *const crate::params::Params,
        bindings: &Bindings,
        samples: [Sample; 2],
        count: usize,
    ) -> Self {
        let mut packed = [core::ptr::null(); 2];
        for slot in 0..count {
            let buffer = bindings.textures[slot];
            if buffer.is_some() && samples[slot].handle == 0 {
                // SAFETY: Only a packed upload uses a CPU mapping here.
                // The hash mixer accepts the full rows, including padding.
                packed[slot] = unsafe {
                    crate::storage_ffi::mapped(buffer, bindings.texture_offsets[slot]).cast()
                };
            }
        }
        Self {
            vertices: vertices.cast(),
            params: params.cast(),
            packed,
            sources: samples,
        }
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<NativePixels>() == 112 && align_of::<NativePixels>() == 8);
    assert!(offset_of!(NativePixels, vertices) == 0 && offset_of!(NativePixels, params) == 8);
    assert!(offset_of!(NativePixels, packed) == 16 && offset_of!(NativePixels, sources) == 32);
};

/// # Safety
/// Lend a completed record, its plans and the corresponding stable mapped
/// bytes under g_lock. Each non-null packed range has pitch * height bytes,
/// including row padding. Each active row fits its pitch. Vertex and parameter
/// ranges cover the emitted vertices and the entire reserved parameter block.
/// The native byte mixer must accept unwritten data, never unwind, and neither
/// modify nor retain any pointer. The GPU may only read these allocations.
pub(crate) unsafe fn hash_draw(
    initial: u64,
    plan: &Plan,
    record: &Record,
    raster: &Raster,
    source: &NativePixels,
    mix: MappedMixer,
) -> u64 {
    let packed = core::array::from_fn(|slot| {
        let start = source.packed[slot];
        if start.is_null() {
            return &[][..];
        }
        let sample = &source.sources[slot];
        let bytes = sample.pitch as usize * sample.height as usize;
        // SAFETY: The staging allocation contains these complete rows. A
        // MaybeUninit view makes no assumption about texels or padding.
        unsafe { core::slice::from_raw_parts(start, bytes) }
    });
    let pixels = Pixels {
        // SAFETY: The emitted count excludes reserved but unused vertices.
        vertices: unsafe { core::slice::from_raw_parts(source.vertices, record.vertex_bytes()) },
        // SAFETY: The whole reservation belongs to this draw, including program tails.
        params: unsafe { core::slice::from_raw_parts(source.params, plan.param_bytes()) },
        packed,
        sources: &source.sources,
    };
    plan.picture(initial, record, raster, pixels, |hash, bytes| {
        // SAFETY: Each range is live for this synchronous call to hash_bytes.
        unsafe { mix(hash, bytes.as_ptr().cast(), bytes.len()) }
    })
}
