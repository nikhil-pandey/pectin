//! Private pipeline.h exports for the compositor.
#![allow(
    unsafe_code,
    reason = "C entry points, locked cache tables and native shader compilation"
)]

use crate::color_nir::Builder;
use crate::pipeline::{self, CACHE_SIZE, CacheSlot, CompilePlan};
use core::ffi::c_void;
use core::ptr::NonNull;

/// # Safety
/// Lend the six live opcode bytes without mutation until return.
// SAFETY: Unique symbol declared in the Metal WindowServer adapter.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_color_program(steps: &[u8; 6]) -> u32 {
    // The top two bits of a valid packed program are always clear.
    crate::color::pack_program(steps).unwrap_or(u32::MAX)
}

#[repr(C)]
pub(crate) struct Pipelines {
    programs: *mut [u32; 31],
    slots: *mut [CacheSlot; CACHE_SIZE],
    device: *mut c_void,
    pipelines: *mut c_void,
}

const _: () = {
    use core::mem::offset_of;
    assert!(align_of::<Pipelines>() == 8);
    assert!(offset_of!(Pipelines, programs) == 0 && offset_of!(Pipelines, slots) == 8);
    assert!(offset_of!(Pipelines, device) == 16 && offset_of!(Pipelines, pipelines) == 24);
    assert!(size_of::<Pipelines>() == 32);
};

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
    /// Hold g_lock and supply a fresh cache slot and an initialized program
    /// table. Mesa allocates two independent shader roots, each consumed
    /// once by the compiler after the builder borrow ends.
    unsafe fn compile(&self, index: u32, key: u64, plan: CompilePlan) -> bool {
        // SAFETY: This unused output is in the disjoint native pipeline array.
        let out = unsafe { crate::v3d::pipeline_at(self.pipelines, index) };
        let start = crate::v3d::monotonic_us();
        // SAFETY: The locked device owns a live GLSL type reference.
        let mut storage = unsafe { Builder::stage(self.device, false) };
        let vs = storage.shader();
        Builder::new(&mut storage).build_vertex();
        // SAFETY: Vertex emission ended the first borrow. Its shader lives
        // independently of the builder slot reused here.
        storage = unsafe { Builder::stage(self.device, true) };
        let fs = storage.shader();
        let fragment = Builder::new(&mut storage);
        // SAFETY: ID assignment finished before this lookup began.
        let programs = pipeline::programs(unsafe { &*self.programs }, key);
        fragment.build_fragment(key, programs);
        // SAFETY: The device owns the output through retirement. V3D consumes
        // both shader roots even when a stage fails to compile.
        let count = unsafe {
            crate::v3d::compile_pipeline(self.device, [vs, fs], &plan.components, plan.target, out)
        };
        let elapsed = crate::v3d::monotonic_us().wrapping_sub(start);
        let status = if count.is_some() {
            "compiled"
        } else {
            "FAILED"
        };
        let instructions = count.unwrap_or(0);
        // SAFETY: The compositor lock guards the log through compilation.
        unsafe {
            crate::runtime_ffi::log(crate::runtime::report::Report::new(format_args!(
                "mfws: pipeline 0x{key:010x} {status} ({elapsed} us, fs {instructions} QPU instructions)"
            )));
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
