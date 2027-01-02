//! Translate one immutable LLVM entry. Keep the module and its data layout
//! live until the shader has been validated or discarded and the arena freed.

use super::{Handle, Value, flow, interface::Signature};
use crate::air2nir::interface::{COMPUTE, FRAGMENT, Interface, VERTEX, Varyings};
use crate::llvm::graph::Cache;
use crate::nir::{Builder, builder::State, calls::Calls, interface::Info, passes, values::Values};
use crate::storage::{Diagnostic, Storage};
use core::ffi::{CStr, c_char};
use core::ptr::null_mut;

// SAFETY: LLVM-C creates a separate layout from the function's module.
// The graph arena and the resulting shader are separately owned.
unsafe extern "C" {
    fn LLVMGetGlobalParent(function: Handle) -> Handle;
    fn LLVMGetDataLayoutStr(module: Handle) -> *const c_char;
    fn LLVMCreateTargetData(layout: *const c_char) -> Handle;
    fn LLVMDisposeTargetData(layout: Handle);
    fn pectin_air_sample_shading(b: Builder<'_>, enabled: bool);
    safe static pectin_air_inline_validate_shader: unsafe extern "C" fn(Handle, *const c_char);
    fn nir_print_shader(shader: Handle, stream: Handle);
    #[cfg_attr(target_os = "macos", link_name = "__stderrp")]
    #[cfg_attr(not(target_os = "macos"), link_name = "stderr")]
    static mut STDERR: Handle;
    fn ralloc_free(shader: Handle);
    fn getenv(name: *const c_char) -> *mut c_char;
}

pub(in crate::llvm) struct Entry<'a> {
    pub function: Value<'a>,
    pub stage: u32,
    pub inputs: Value<'a>,
    pub outputs: Value<'a>,
    pub opencl: bool,
}

impl Entry<'_> {
    /// # Safety
    /// Supply the entry and metadata from one live, immutable module and
    /// its device. The output records are exclusive through translation.
    pub(in crate::llvm) unsafe fn emit(
        self,
        device: Handle,
        name: &CStr,
        info: &mut Info,
        vary: Option<&mut Varyings>,
        error: Diagnostic<'_>,
    ) -> Handle {
        // Match the checked Mesa stage constants. Compute defaults to
        // (64, 1, 1) before runtime dispatch metadata overrides it.
        info.stage = match self.stage {
            VERTEX => 0,
            FRAGMENT => 4,
            COMPUTE => 5,
            _ => unreachable!(),
        };
        let workgroup_x = if self.stage == COMPUTE { 64 } else { 0 };
        // SAFETY: The function is attached to its live module. Supply a
        // checked stage and a fixed initial width only for compute.
        let (layout, cache, mut storage) = unsafe {
            let module = LLVMGetGlobalParent(self.function.0);
            let layout = LLVMCreateTargetData(LLVMGetDataLayoutStr(module));
            (
                layout,
                Cache::new(),
                State::new(device, name, info.stage, workgroup_x),
            )
        };
        let shader = storage.shader();
        // SAFETY: No graph or layout borrow escapes the translation.
        // Complete the shader first, then release the cache and target
        // layout exactly once on both success and failure.
        unsafe {
            let phis = Storage::default();
            let mut values = Values::new(storage.borrow(), &cache, layout, info, error, &phis);
            self.translate(shader, vary, &mut values);
            let result = if values.failed() {
                ralloc_free(shader);
                null_mut()
            } else {
                pectin_air_inline_validate_shader(shader, c"air2nir".as_ptr());
                shader
            };
            drop(cache);
            LLVMDisposeTargetData(layout);
            result
        }
    }
}

impl<'a> Entry<'a> {
    /// # Safety
    /// Use the initialized graph, shader and values from this entry's emit.
    unsafe fn translate(
        self,
        shader: Handle,
        vary: Option<&mut Varyings>,
        values: &mut Values<'a>,
    ) {
        let mut io = Interface {
            stage: self.stage,
            opencl: self.opencl,
            ..Interface::default()
        };
        // SAFETY: The function and its metadata belong to the immutable module.
        let signature = unsafe { Signature::new(self.function) };
        let bound = signature.bind(values, &mut io, vary, self.inputs, self.outputs);
        let info = values.info();
        info.tg_buffer_mask = io.tg_mask;
        info.tile_rt_mask = io.tile_mask;
        let bound = bound.map_err(|error| error.report(values.error()));
        if self.stage == FRAGMENT {
            // SAFETY: This is the live fragment builder. Publish the
            // completed prefix even on a binding failure.
            unsafe { pectin_air_sample_shading(values.b, io.per_sample) };
        }
        let Ok(bindings) = bound else { return };
        if values.failed() {
            return;
        }

        let mut calls = Calls::new(io, values);
        // SAFETY: The bound metadata and cache belong to this entry.
        if !unsafe { flow::emit(shader, self.function, &bindings, values, &mut calls) } {
            return;
        }
        if let Some(block) = calls.allocation(values.b, values.info()) {
            values.info().imageblock_shared_base = block.base;
            values.patch_imageblock(block.base);
            values.b.set_shared_size(block.shared_size);
        }

        let (subgroups, gradients) = calls.flags();
        // SAFETY: The CFG is complete. Only copied flags enter lowering,
        // which may invalidate shader definitions and block mappings.
        let finished = unsafe {
            passes::finish(
                shader,
                values.b.compute(),
                values.private_arrays(),
                subgroups,
                values.int64,
                gradients,
            )
        };
        if !finished {
            // SAFETY: The environment query uses a static C name. Only
            // presence matters. Logging reads the shader before cleanup.
            unsafe {
                if !getenv(c"MFCS_LOG_INT64".as_ptr()).is_null() {
                    nir_print_shader(shader, STDERR);
                }
            }
            values
                .error()
                .push(b"a 64-bit integer operation has no 32-bit form");
        }
    }
}
