//! Fallible allocation and ownership of the diagnostic's NIR and pipelines.

use super::{Buffer, Context, free, malloc};
use crate::compute_ffi;
use crate::shader::{ComputePipeline, RenderPipeline, ffi};
use core::ffi::c_void;
use core::ptr::{NonNull, null_mut};

// SAFETY: Mesa's ralloc.h accepts null or the root of an owned ralloc tree.
unsafe extern "C" {
    fn ralloc_free(value: *mut c_void);
}

pub struct Pipeline<'a> {
    context: &'a Context,
    pub(crate) raw: NonNull<RenderPipeline>,
    pub counts: [u32; 3],
}

pub struct Compute<'a> {
    context: &'a Context,
    raw: NonNull<ComputePipeline>,
    pub shared: u32,
}

impl Context {
    /// # Safety
    /// Transfer the matching vertex and fragment NIR roots to this device.
    /// Both must be independent and have the indicated attribute layout.
    pub unsafe fn compile(
        &self,
        stages: [*mut c_void; 2],
        components: [u8; 2],
        depth_only: bool,
        mask: u32,
    ) -> Option<Pipeline<'_>> {
        // SAFETY: The caller transfers both stages and their two-attribute layout.
        unsafe { self.compile_stages(stages, &components, depth_only, mask, self.log) }
    }

    /// # Safety
    /// Transfer independent vertex and fragment NIR roots to this device.
    /// Supply up to 16 attribute widths in slot order and lend a writable
    /// FILE or null until the call returns.
    pub unsafe fn compile_stages(
        &self,
        stages: [*mut c_void; 2],
        components: &[u8],
        depth_only: bool,
        mask: u32,
        log: *mut c_void,
    ) -> Option<Pipeline<'_>> {
        assert!(components.len() <= 16);
        // SAFETY: The compiler initializes this exclusive pipeline in place.
        let raw = unsafe { malloc(size_of::<RenderPipeline>()) };
        let Some(raw) = NonNull::new(raw.cast::<RenderPipeline>()) else {
            for stage in stages {
                // SAFETY: Allocation failed before transferring either root.
                unsafe { ralloc_free(stage) };
            }
            return None;
        };
        // SAFETY: The compiler consumes both NIR roots, even on failure.
        // The attributes and output are disjoint from the live device.
        let ok = unsafe {
            ffi::compile_diagnostic(
                self.device.as_ptr(),
                stages,
                components,
                depth_only,
                mask,
                raw.as_ptr(),
                log,
            )
        };
        if !ok {
            // SAFETY: The compiler already released partial pipeline state.
            unsafe { free(raw.as_ptr().cast()) };
            return None;
        }
        // SAFETY: A successful compilation initializes the full pipeline.
        let pipeline = unsafe { raw.as_ref() };
        let counts = [
            pipeline.cs.qpu_count,
            pipeline.vs.qpu_count,
            pipeline.fs.qpu_count,
        ];
        Some(Pipeline {
            context: self,
            raw,
            counts,
        })
    }

    /// # Safety
    /// Transfer an independent compute NIR root matching this device.
    pub unsafe fn compute(&self, shader: *mut c_void) -> Option<Compute<'_>> {
        // SAFETY: The caller transfers this shader and the context retains its log.
        unsafe { self.compute_logged(shader, self.log) }
    }

    /// # Safety
    /// Transfer an independent compute NIR root matching this device.
    /// Lend a writable FILE or null until the call returns.
    pub unsafe fn compute_logged(
        &self,
        shader: *mut c_void,
        log: *mut c_void,
    ) -> Option<Compute<'_>> {
        // SAFETY: The compiler initializes this exclusive pipeline in place.
        let raw = unsafe { malloc(size_of::<ComputePipeline>()) };
        let Some(raw) = NonNull::new(raw.cast::<ComputePipeline>()) else {
            // SAFETY: The NIR root has not yet reached the compiler.
            unsafe { ralloc_free(shader) };
            return None;
        };
        // SAFETY: Compilation consumes the shader and retains no output pointer.
        if !unsafe { ffi::compile_compute(self.device.as_ptr(), shader, 0, raw.as_ptr(), log) } {
            // SAFETY: The compiler already released partial pipeline state.
            unsafe { free(raw.as_ptr().cast()) };
            return None;
        }
        // SAFETY: Compilation initialized all compute metadata.
        let shared = unsafe { raw.as_ref() }.shared_size;
        Some(Compute {
            context: self,
            raw,
            shared,
        })
    }
}

impl Compute<'_> {
    pub fn instruction_count(&self) -> u32 {
        // SAFETY: The compute shader remains uploaded until Drop.
        unsafe { self.raw.as_ref().cs.qpu_count }
    }

    /// # Safety
    /// All bindings must belong to this context and cover the pipeline's
    /// workgroups and uniform reads. Exclude conflicting CPU and GPU access
    /// and serialize use of the device through this blocking submission.
    pub unsafe fn dispatch(
        &self,
        groups: u32,
        a: &Buffer<'_>,
        b: &Buffer<'_>,
        extra: Option<(&Buffer<'_>, &Buffer<'_>)>,
    ) -> bool {
        let (c, uniform) = extra.map_or((null_mut(), null_mut()), |(c, u)| {
            (c.bo.as_ptr(), u.bo.as_ptr())
        });
        // SAFETY: The caller retains the validated bindings through dispatch.
        // This pipeline is immutable until Drop.
        unsafe {
            compute_ffi::dispatch_diagnostic(
                self.context.device.as_ptr(),
                self.raw.as_ref(),
                groups,
                [a.bo.as_ptr(), b.bo.as_ptr(), c],
                uniform,
            )
        }
    }
}

impl Pipeline<'_> {
    /// # Safety
    /// Lend a writable FILE for the selected coordinate, vertex or fragment stage.
    pub unsafe fn disassemble(&self, index: usize, out: *mut c_void) {
        // SAFETY: All three uploaded shaders belong to this pipeline.
        let pipe = unsafe { self.raw.as_ref() };
        let shader = [&pipe.cs, &pipe.vs, &pipe.fs][index];
        // SAFETY: The pipeline retains its device and the caller lends the stream.
        unsafe { ffi::disassemble(self.context.device.as_ptr(), shader, out) }
    }
}

impl Drop for Compute<'_> {
    fn drop(&mut self) {
        // SAFETY: Every dispatch finishes before its pipeline borrow ends.
        unsafe {
            ffi::destroy_compute(self.context.device.as_ptr(), self.raw.as_mut());
            free(self.raw.as_ptr().cast());
        }
    }
}

impl Drop for Pipeline<'_> {
    fn drop(&mut self) {
        // SAFETY: All dependent jobs borrow this pipeline until retirement.
        unsafe {
            ffi::destroy_pipeline(self.context.device.as_ptr(), self.raw.as_mut());
            free(self.raw.as_ptr().cast());
        }
    }
}
