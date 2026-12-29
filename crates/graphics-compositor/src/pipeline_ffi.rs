//! Private pipeline.h exports for the compositor.
#![allow(
    unsafe_code,
    reason = "C entry points, locked cache tables and native shader compilation"
)]

#[cfg(feature = "comparison")]
use crate::pipeline::Pipeline;
use crate::pipeline::{self, CACHE_SIZE, CacheSlot, CompilePlan};

#[cfg(feature = "comparison")]
// SAFETY: Unique by-value entry point matching pipeline.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pipeline_key(settings: Pipeline) -> u64 {
    settings.key()
}

// SAFETY: Unique mfws.h entry point shared with the Objective-C stand-in.
#[unsafe(no_mangle)]
extern "C" fn mfws_cprog_ok(program: u32) -> i32 {
    i32::from(crate::color::program_supported(program))
}

#[cfg(feature = "comparison")]
type Off = unsafe extern "C" fn(*const core::ffi::c_char) -> bool;

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the synchronous switch reader, accepting a static C string.
// SAFETY: Unique definition of the pipeline.h export.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_copy_trim(op: i32, edge: u32, format: i32, off: Off) -> bool {
    // SAFETY: The switch name is immutable and lives for the whole call.
    pipeline::copy_trim(op, edge, format, || unsafe { off(c"copytrim".as_ptr()) })
}

#[cfg(feature = "comparison")]
type Draw = *const core::ffi::c_void;

#[cfg(feature = "comparison")]
/// # Safety
/// Lend the initialized program table exclusively under g_lock, disjoint
/// from the normalized stages, live draw and output. The synchronous native
/// projection reads only the requested texture and never accesses the table.
// SAFETY: Unique export matching pipeline.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texture_keys(
    programs: &mut [u32; 31],
    stages: &crate::drawing::Stages,
    draw: Draw,
    texture: unsafe extern "C" fn(Draw, u32, i32) -> pipeline::Texture,
    blocks: *mut u32,
) -> u64 {
    let (key, count) = pipeline::texture_keys(programs, stages, |slot, format| {
        // SAFETY: The stage selector requests only used slots 0 and 1.
        unsafe { texture(draw, slot as u32, format) }
    });
    // SAFETY: The caller lends a writable, disjoint block count.
    unsafe { blocks.write(count) };
    key
}

#[cfg(feature = "comparison")]
/// # Safety
/// The caller lends a two-plane texture's inline matrix. Only coefficients
/// reached by the filter checks must be initialized. The switch reader
/// accepts a static, nul-terminated name and returns synchronously.
// SAFETY: Unique definition of the pipeline.h export.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_video_texels(
    width: u32,
    height: u32,
    chroma_width: u32,
    chroma_height: u32,
    pitch: u32,
    matrix: &[core::mem::MaybeUninit<f32>; 12],
    off: Off,
) -> bool {
    pipeline::video_texels(
        [width, height],
        [chroma_width, chroma_height],
        pitch,
        // SAFETY: The filter checks only initialized coefficients in their original order.
        |i| unsafe { matrix[i].assume_init() },
        // SAFETY: The switch name is immutable and lives for the whole call.
        || unsafe { off(c"videofilter".as_ptr()) },
    )
}

type Compile = unsafe extern "C" fn(u32, u64, CompilePlan) -> bool;

#[cfg(not(feature = "comparison"))]
#[repr(C)]
pub(crate) struct Pipelines {
    programs: *mut [u32; 31],
    slots: *mut [CacheSlot; CACHE_SIZE],
    compile: Compile,
    at: unsafe extern "C" fn(u32) -> crate::storage::Handle,
}

#[cfg(not(feature = "comparison"))]
const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Pipelines>() == 32 && align_of::<Pipelines>() == 8);
    assert!(offset_of!(Pipelines, programs) == 0 && offset_of!(Pipelines, slots) == 8);
    assert!(offset_of!(Pipelines, compile) == 16 && offset_of!(Pipelines, at) == 24);
};

#[cfg(not(feature = "comparison"))]
impl Pipelines {
    /// # Safety
    /// Hold g_lock with the color programs exclusively available. Each
    /// texture projection may inspect the draw and diagnostic switches only.
    pub(crate) unsafe fn keys(
        &self,
        stages: &crate::drawing::Stages,
        source: impl Fn(usize, i32) -> pipeline::Texture,
    ) -> (u64, u32) {
        // SAFETY: The initialized table is disjoint from the draw. Release
        // it before a miss can build shaders using the selected programs.
        pipeline::texture_keys(unsafe { &mut *self.programs }, stages, source)
    }

    /// # Safety
    /// Hold g_lock with the cache metadata exclusively available and no
    /// outstanding program borrow. Compilation cannot reenter this lookup.
    pub(crate) unsafe fn lookup(&self, key: u64) -> crate::storage::Handle {
        // SAFETY: pipeline.h grants exclusive access to all initialized slots.
        let slots = unsafe { &mut *self.slots };
        let index = pipeline::cached_pipeline(slots, key, |index, plan| {
            // SAFETY: The disjoint native array has a pipeline for each slot.
            // The compiler may read the program table while populating it.
            unsafe { (self.compile)(index, key, plan) }
        })?;
        // SAFETY: Only a successfully compiled, bounded slot can be returned.
        unsafe { (self.at)(index) }
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Under g_lock, lend an aligned, initialized, exclusive table of CACHE_SIZE
/// entries through the call. The synchronous compiler must accept the given
/// slot, key and plan without accessing the table or reentering this lookup.
// SAFETY: Unique definition of the pipeline.h export.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cached_pipeline(
    slots: *mut [CacheSlot; CACHE_SIZE],
    key: u64,
    compile: Compile,
) -> u32 {
    // SAFETY: The caller exclusively lends all initialized slots under g_lock.
    let slots = unsafe { &mut *slots };
    pipeline::cached_pipeline(slots, key, |index, plan| {
        // SAFETY: The live callback receives a bounded index and a by-value
        // plan. Its compiled pipeline storage is disjoint from the metadata.
        unsafe { compile(index, key, plan) }
    })
    .unwrap_or(CACHE_SIZE as u32)
}
