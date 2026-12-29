//! Translate one immutable entry. The module stays live until the shader
//! has been validated or discarded and its translation arena released.

use super::{Handle, Value, flow, interface::Signature};
use crate::air2nir::interface::{Interface, Varyings};
use crate::nir::{passes, values::Values};
use core::{ffi::c_char, mem::offset_of};

#[repr(C)]
struct Start<'a> {
    values: Values<'a>,
    io: *mut Interface,
    vary: *mut Varyings,
    shader: Handle,
}

const _: () = {
    type State = Start<'static>;
    assert!(size_of::<State>() == 80 && align_of::<State>() == 8);
    assert!(offset_of!(State, values) == 0 && offset_of!(State, io) == 56);
    assert!(offset_of!(State, vary) == 64 && offset_of!(State, shader) == 72);
};

// SAFETY: The air2nir.c adapters allocate, update and release Mesa objects
// owned by the exclusive translation context. Only a successful shader escapes.
unsafe extern "C" {
    fn pectin_air_start<'a>(
        ctx: Handle,
        device: Handle,
        name: *const c_char,
        stage: u32,
        function: Handle,
    ) -> Start<'a>;
    fn pectin_air_publish_interface(ctx: Handle);
    fn pectin_air_patch_imageblock(ctx: Handle, base: u32);
    fn pectin_air_log_int64(ctx: Handle);
    fn pectin_air_end(ctx: Handle) -> Handle;
}

impl<'a> Start<'a> {
    /// # Safety
    /// Use the context, entry and metadata passed to emit for this state.
    unsafe fn translate(
        &mut self,
        ctx: Handle,
        entry: Value<'a>,
        inputs: Value<'a>,
        outputs: Value<'a>,
    ) {
        let values = &mut self.values;
        // SAFETY: The initialized interface and optional varying table are
        // disjoint from the output slots, value cache and builder. Binding
        // does not expose them to Mesa before these borrows end.
        let bound = unsafe {
            let io = &mut *self.io;
            let signature = Signature::new(entry);
            let result = signature.bind(values, io, self.vary.as_mut(), inputs, outputs);
            let info = values.info();
            info.tg_buffer_mask = io.tg_mask;
            info.tile_rt_mask = io.tile_mask;
            result
        };
        let bound = bound.map_err(|error| error.report(values.error()));
        // SAFETY: Publish the completed prefix even on a binding failure.
        unsafe { pectin_air_publish_interface(ctx) };
        let Ok(bindings) = bound else { return };
        if values.failed() {
            return;
        }

        // SAFETY: The module, bindings and per-entry arena stay live through
        // emission. The builder and cache remain exclusive to this pass.
        let Some(calls) = (unsafe { flow::emit(ctx, entry, &bindings, values) }) else {
            return;
        };
        if let Some(block) = calls.allocation(values.b, values.info()) {
            values.info().imageblock_shared_base = block.base;
            // SAFETY: An explicit imageblock has a shader-owned base constant.
            unsafe { pectin_air_patch_imageblock(ctx, block.base) };
            values.b.set_shared_size(block.shared_size);
        }

        let (subgroups, gradients) = calls.flags();
        // SAFETY: The CFG is complete. Only copied flags enter lowering,
        // which may invalidate shader definitions and block mappings.
        let finished = unsafe {
            passes::finish(
                self.shader,
                values.b.compute(),
                values.private_arrays(),
                subgroups,
                values.int64,
                gradients,
            )
        };
        if !finished {
            // SAFETY: Logging reads the still-live shader before cleanup.
            unsafe { pectin_air_log_int64(ctx) };
            values
                .error()
                .push(b"a 64-bit integer operation has no 32-bit form");
        }
    }
}

/// # Safety
/// Supply an exclusive initialized context, its device, live C name, valid
/// stage and immutable entry with metadata from the context's LLVM module.
/// The optional varying table is initialized, disjoint and exclusive.
pub(in crate::llvm) unsafe fn emit<'a>(
    ctx: Handle,
    device: Handle,
    name: *const c_char,
    entry: Value<'a>,
    stage: u32,
    inputs: Value<'a>,
    outputs: Value<'a>,
) -> Handle {
    // SAFETY: No arena-backed reference survives translate. End runs once
    // for every start, including binding, emission and lowering failures.
    unsafe {
        pectin_air_start(ctx, device, name, stage, entry.0).translate(ctx, entry, inputs, outputs);
        pectin_air_end(ctx)
    }
}
