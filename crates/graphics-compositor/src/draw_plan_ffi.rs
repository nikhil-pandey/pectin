//! draw_plan.h ABI for the WindowServer compositor. Every borrow is scoped
//! to one planning operation under g_lock, ending before submission or reuse.
#![allow(
    unsafe_code,
    reason = "Native draw records and opaque mapped byte ranges"
)]

use crate::draw_plan::{self, Bindings, Part, Pixels, Plan, Record, Room, Sample};
use crate::stage::Raster;
use crate::storage::{Handle, StreamBuffers};
#[cfg(feature = "comparison")]
use crate::{
    draw_plan::{Action, Inputs, Progress},
    pipeline::Pipeline,
    schedule::Pending,
    validation::Surface,
};
use core::ffi::c_void;
#[cfg(feature = "comparison")]
use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;

// Borrow just the fields that the compositor needs. V3D checks the two
// command lists on the original job, including its failure flag.
#[repr(C)]
pub(crate) struct DrawJob {
    pub(crate) job: *mut c_void,
    buffers: *const Handle,
    count: *const u32,
    foreign: *const u32,
    pub(crate) second_store: *const bool,
    pub(crate) copy: *const bool,
    #[cfg(feature = "comparison")]
    pub(crate) streams: unsafe extern "C" fn() -> StreamBuffers,
    #[cfg(not(feature = "comparison"))]
    streams: *const crate::storage_ffi::StreamStorage,
    #[cfg(feature = "comparison")]
    has_room: unsafe extern "C" fn(*const c_void, u32, u32) -> bool,
}

impl DrawJob {
    /// # Safety
    /// Supply the current initialized recording slot under g_lock.
    /// Release all queue and upload-pool borrows before the query.
    pub(crate) unsafe fn streams(&self) -> StreamBuffers {
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted job lends the three handles synchronously.
        unsafe {
            (self.streams)()
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The immutable table belongs to the locked active job.
        unsafe {
            (*self.streams).buffers()
        }
    }

    #[cfg(not(feature = "comparison"))]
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
        if unsafe { crate::v3d::encode_draw(self.job, fill) } {
            return true;
        }
        // SAFETY: The failed draw has released the job. Return pending AIR
        // receipts before the caller closes and destroys the recording.
        unsafe {
            (*order.finish)
                .waits
                .recover(c"draw encoding failed".as_ptr())
        };
        false
    }

    /// # Safety
    /// Hold g_lock and supply a snapshot of this recording. When active,
    /// the pointers name initialized fields of the same job. Its BO prefix
    /// stays live and unchanged until the check returns.
    pub(crate) unsafe fn check<T>(
        &self,
        mut room: Room,
        check: impl FnOnce(&Room, &[Handle]) -> T,
    ) -> T {
        if !room.active {
            return check(&room, &[]);
        }
        // SAFETY: Active draw and scanout jobs own initialized streams and
        // controls. Both native queries are read-only and synchronous.
        unsafe {
            room.streams = self.streams();
            room.count = *self.count;
            room.foreign = *self.foreign;
            room.second_store = *self.second_store;
            room.copy = *self.copy;
            #[cfg(feature = "comparison")]
            let has_room = self.has_room;
            #[cfg(not(feature = "comparison"))]
            let has_room = crate::v3d::has_room;
            room.commands_fit = has_room(self.job, draw_plan::BCL_BYTES, draw_plan::INDIRECT_BYTES);
        }
        let buffers = if room.count == 0 {
            &[]
        } else {
            // SAFETY: The locked job lends exactly its initialized BO prefix.
            unsafe { core::slice::from_raw_parts(self.buffers, room.count as usize) }
        };
        check(&room, buffers)
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<DrawJob>() == 8);
    assert!(offset_of!(DrawJob, job) == 0 && offset_of!(DrawJob, buffers) == 8);
    assert!(offset_of!(DrawJob, count) == 16 && offset_of!(DrawJob, foreign) == 24);
    assert!(offset_of!(DrawJob, second_store) == 32 && offset_of!(DrawJob, copy) == 40);
    assert!(offset_of!(DrawJob, streams) == 48);
    #[cfg(feature = "comparison")]
    assert!(size_of::<DrawJob>() == 64 && offset_of!(DrawJob, has_room) == 56);
    #[cfg(not(feature = "comparison"))]
    assert!(size_of::<DrawJob>() == 56);
};

#[cfg(feature = "comparison")]
/// # Safety
/// Lend an exclusive zero-initialized plan, then its updated state in slot
/// order. Supply one initialized surface per used texture slot (zero or one).
// SAFETY: Unique draw_plan.h export, returning null or a static diagnostic.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_input(
    inputs: &mut Inputs,
    slot: u32,
    src: Surface,
    op: i32,
    target: u32,
) -> *const c_char {
    inputs
        .prepare(slot, src, op, target)
        .err()
        .map_or(core::ptr::null(), CStr::as_ptr)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the same plan exclusively after completing its snapshot lookups.
// SAFETY: Unique definition matching draw_plan.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_reserve_inputs(inputs: &mut Inputs) -> bool {
    inputs.reserve()
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the initialized pipeline and an accepted raster plan. The block
/// count is the number of texture programs in the key (at most two).
// SAFETY: Unique definition matching draw_plan.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_plan_draw(
    pipeline: &Pipeline,
    raster: &Raster,
    textures: u64,
    blocks: u32,
    unbounded: bool,
    cropped: bool,
    prior_ops: u32,
) -> Plan {
    Plan::new(
        pipeline, raster, textures, blocks, unbounded, cropped, prior_ops,
    )
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend initialized plans, batch metadata and all NSUB cache flags. For an
/// active job, provide count immutable BO pointers. No BO is dereferenced.
// SAFETY: Unique definition matching draw_plan.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_action(
    plan: &Plan,
    inputs: &Inputs,
    batch: &Room,
    readers: &Pending,
    bos: *const Handle,
) -> Action {
    let buffers = if !batch.active || batch.count == 0 {
        &[]
    } else {
        // SAFETY: Only the active prefix of the locked job's list is initialized.
        unsafe { core::slice::from_raw_parts(bos, batch.count as usize) }
    };
    plan.action(inputs, batch, readers, buffers)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the zeroed mf_draw exclusively and supply disjoint initialized
/// bindings. A null raster selects the full-screen presentation copy. Keep
/// the native objects named in the record alive for the V3D encoder.
// SAFETY: draw_plan.h checks the complete prefix through write_disable.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_record(
    out: &mut Record,
    bindings: &Bindings,
    raster: Option<&Raster>,
) {
    out.write(bindings, raster);
}

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the current batch's initialized progress exclusively after a
/// successful draw, with the actual number of emitted vertices.
// SAFETY: Unique definition matching draw_plan.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_record_draw(
    progress: &mut Progress,
    op: u32,
    vertices: u32,
    params: u32,
) -> bool {
    progress.record(op, vertices, params)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the first validated blur draw's initialized tap pairs.
// SAFETY: Unique definition matching draw_plan.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_blur_reach(
    offsets: *const [f32; 2],
    taps: u32,
    width: u32,
    height: u32,
) -> i32 {
    // SAFETY: stage validation limits blur_taps to 1..=8. Unwritten trailing
    // entries of the fixed client array are outside this slice.
    let offsets = unsafe { core::slice::from_raw_parts(offsets, taps.min(8) as usize) };
    draw_plan::blur_reach(offsets, width, height)
}

#[repr(C)]
pub(crate) struct NativePixels {
    vertices: *const MaybeUninit<u8>,
    params: *const MaybeUninit<u8>,
    packed: [*const MaybeUninit<u8>; 2],
    sources: [Sample; 2],
}

#[cfg(not(feature = "comparison"))]
impl NativePixels {
    /// # Safety
    /// Lend the emitted ranges and their live bindings for this draw.
    /// Every bound CPU upload must retain its admitted packed mapping.
    pub(crate) unsafe fn emitted(
        vertices: *const crate::geometry_ffi::Vertex,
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

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the same stable mapped ranges and synchronous mixer as hash_draw.
// SAFETY: Unique definition matching draw_plan.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_hash_draw(
    initial: u64,
    plan: &Plan,
    record: &Record,
    raster: &Raster,
    source: &NativePixels,
    mix: crate::recording_ffi::Mixer,
) -> u64 {
    // SAFETY: The comparison lends the completed draw and mapped rows.
    unsafe { hash_draw(initial, plan, record, raster, source, mix) }
}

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
    mix: crate::recording_ffi::Mixer,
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
    plan.picture(initial, record, raster, pixels, |hash, part| {
        let (data, len) = match part {
            Part::Words(words) => (words.as_ptr().cast(), size_of_val(words)),
            Part::Factors(factors) => (factors.as_ptr().cast(), size_of_val(factors)),
            Part::Raw(bytes) => (bytes.as_ptr().cast(), bytes.len()),
        };
        // SAFETY: Each range is live for this synchronous call to hash_bytes.
        unsafe { mix(hash, data, len) }
    })
}
