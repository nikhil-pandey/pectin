//! Private pipeline.h exports for the compositor.
#![allow(
    unsafe_code,
    reason = "C entry points, locked cache tables and native shader compilation"
)]

use crate::color_nir::Builder;
#[cfg(feature = "comparison")]
use crate::pipeline::Pipeline;
use crate::pipeline::{self, CACHE_SIZE, CacheSlot, CompilePlan};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

#[cfg(feature = "comparison")]
// SAFETY: Unique by-value entry point matching pipeline.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_pipeline_key(settings: Pipeline) -> u64 {
    settings.key()
}

#[cfg(any(feature = "comparison", feature = "compiler-test"))]
// SAFETY: Unique by-value validator for the C fixtures and reference Metal device.
#[unsafe(no_mangle)]
extern "C" fn mfws_cprog_ok(program: u32) -> i32 {
    i32::from(crate::color::program_supported(program))
}

/// # Safety
/// Lend the six live opcode bytes without mutation until return.
// SAFETY: Unique symbol declared in the Metal WindowServer adapter.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_color_program(steps: &[u8; 6]) -> u32 {
    // The top two bits of a valid packed program are always clear.
    crate::color::pack_program(steps).unwrap_or(u32::MAX)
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

// Only the native initializer and Mesa operations access this storage.
// color_nir.h checks the layout for both supported architectures.
#[repr(C, align(8))]
struct MesaBuilder([u8; 40]);

type BeginShader = for<'a> unsafe extern "C" fn(
    &'a mut MaybeUninit<MesaBuilder>,
    bool,
    &mut *mut c_void,
) -> Builder<'a>;

#[repr(C)]
pub(crate) struct Pipelines {
    programs: *mut [u32; 31],
    slots: *mut [CacheSlot; CACHE_SIZE],
    device: *mut c_void,
    pipelines: *mut c_void,
    begin: BeginShader,
    now_us: unsafe extern "C" fn() -> u64,
    #[cfg(feature = "comparison")]
    report: unsafe extern "C" fn(u64, bool, u64, u32),
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<MesaBuilder>() == 40 && align_of::<MesaBuilder>() == 8);
    assert!(align_of::<Pipelines>() == 8);
    assert!(offset_of!(Pipelines, programs) == 0 && offset_of!(Pipelines, slots) == 8);
    assert!(offset_of!(Pipelines, device) == 16 && offset_of!(Pipelines, pipelines) == 24);
    assert!(offset_of!(Pipelines, begin) == 32 && offset_of!(Pipelines, now_us) == 40);
    #[cfg(feature = "comparison")]
    assert!(offset_of!(Pipelines, report) == 48 && size_of::<Pipelines>() == 56);
    #[cfg(not(feature = "comparison"))]
    assert!(size_of::<Pipelines>() == 48);
};

impl Pipelines {
    #[cfg(not(feature = "comparison"))]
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
    /// Hold g_lock and supply a fresh cache slot and an initialized program
    /// table. The native initializer fills the borrowed stack storage and
    /// transfers a fresh, independently allocated shader root on each call.
    unsafe fn compile(&self, index: u32, key: u64, plan: CompilePlan) -> bool {
        // SAFETY: This unused output is in the disjoint native pipeline array.
        let out = unsafe { crate::v3d::pipeline_at(self.pipelines, index) };
        // SAFETY: Clock and log callbacks are synchronous and do not reenter.
        let start = unsafe { (self.now_us)() };
        let mut storage = MaybeUninit::uninit();
        let mut vs = core::ptr::null_mut();
        let mut fs = core::ptr::null_mut();
        // SAFETY: The returned builder borrows the exclusive stack slot
        // through emission. The shader itself stays owned by its Mesa root.
        unsafe { (self.begin)(&mut storage, false, &mut vs) }.build_vertex();
        // SAFETY: Vertex emission ended the first borrow. The program table
        // under g_lock is disjoint from both the output and the cache slots.
        let fragment = unsafe { (self.begin)(&mut storage, true, &mut fs) };
        // SAFETY: ID assignment finished before this lookup began.
        let programs = pipeline::programs(unsafe { &*self.programs }, key);
        fragment.build_fragment(key, programs);
        // SAFETY: The device owns the output through retirement. V3D consumes
        // both shader roots even when a stage fails to compile.
        let count = unsafe {
            crate::v3d::compile_pipeline(self.device, [vs, fs], &plan.components, plan.target, out)
        };
        // SAFETY: Read the clock after both stages and report only copied values.
        unsafe {
            let elapsed = (self.now_us)().wrapping_sub(start);
            #[cfg(feature = "comparison")]
            (self.report)(key, count.is_some(), elapsed, count.unwrap_or(0));
            #[cfg(not(feature = "comparison"))]
            {
                let status = if count.is_some() {
                    "compiled"
                } else {
                    "FAILED"
                };
                let instructions = count.unwrap_or(0);
                crate::runtime_ffi::log(crate::runtime::report::Report::new(format_args!(
                    "mfws: pipeline 0x{key:010x} {status} ({elapsed} us, fs {instructions} QPU instructions)"
                )));
            }
        }
        count.is_some()
    }

    /// # Safety
    /// Hold g_lock with the cache metadata exclusively available and no
    /// outstanding program borrow. Compilation cannot reenter this lookup.
    pub(crate) unsafe fn lookup(&self, key: u64) -> crate::storage::Handle {
        // SAFETY: pipeline.h grants exclusive access to all initialized slots.
        let slots = unsafe { &mut *self.slots };
        let index = pipeline::cached_pipeline(slots, key, |index, plan| {
            // SAFETY: The disjoint native array has an unused output at index.
            unsafe { self.compile(index, key, plan) }
        })?;
        // SAFETY: Only a successfully compiled, bounded slot can be returned.
        NonNull::new(unsafe { crate::v3d::pipeline_at(self.pipelines, index) })
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the same locked cache and builder initializer required by lookup.
// SAFETY: Sole comparison entry for the retained get_pipe adapter.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pipeline_lookup(
    pipelines: &Pipelines,
    key: u64,
) -> crate::storage::Handle {
    // SAFETY: The caller holds g_lock throughout this cache request.
    unsafe { pipelines.lookup(key) }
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
    compile: unsafe extern "C" fn(u32, u64, CompilePlan) -> bool,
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
