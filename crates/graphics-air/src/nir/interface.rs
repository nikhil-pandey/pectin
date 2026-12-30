//! Mesa shader variables and the translation record shared with the compiler.
//! All native objects belong to the current shader and remain live through
//! the last return store.

use super::{Builder, Def, Local};
use crate::air2nir::{
    interface::{InputOp, OutputOp, Plan},
    pointer::offset::Resource,
    texture::InlineSamplers,
};
use core::{ffi::c_char, mem::offset_of, ptr::null};

// mf_air_to_nir_linked zeroes the entire record before translating the
// module. Only the current translator may access it until publication.
#[repr(C)]
pub struct Info {
    pub(crate) stage: i32,
    pub(crate) vertex_input_mask: u32,
    pub(crate) vertex_input_components: [u8; 16],
    pub(crate) buffer_mask: u32,
    pub(crate) buffer_size: [u32; 31],
    pub(crate) texture_mask: u32,
    pub(crate) sampler_mask: u32,
    pub(crate) render_target_mask: u32,
    pub(crate) inline_sampler_count: u32,
    pub(crate) inline_sampler_bits: InlineSamplers,
    pub(crate) instructions: u32,
    pub(crate) blocks: u32,
    pub(crate) phis: u32,
    pub(crate) function_constants: [u64; 2],
    pub(crate) fb_fetch_mask: u32,
    pub(crate) texture_dim: [u8; 16],
    pub(crate) imageblock_pixel_bytes: u32,
    pub(crate) imageblock_shared_base: u32,
    pub(crate) imageblock_min_w: u32,
    pub(crate) imageblock_min_h: u32,
    pub(crate) tile_rt_mask: u32,
    pub(crate) tg_buffer_mask: u32,
    pub(crate) tg_buffer_size: [u32; 31],
    pub(crate) writes_layer: bool,
    pub(crate) reads_layer: bool,
    pub(crate) writes_stencil: bool,
    pub(crate) writes_point_size: bool,
    pub(crate) reads_point_coord: bool,
    pub(crate) reads_addresses: bool,
    pub(crate) writes_addresses: bool,
    pub(crate) arg_resources: [Resource; 32],
    pub(crate) arg_resource_count: u32,
}

impl Info {
    pub fn threadgroup_mask(&self) -> u32 {
        self.tg_buffer_mask
    }

    pub fn threadgroup_size(&self, index: u32) -> u32 {
        self.tg_buffer_size
            .get(index as usize)
            .copied()
            .unwrap_or(0)
    }

    pub fn imageblock_pixel_bytes(&self) -> u32 {
        self.imageblock_pixel_bytes
    }

    pub fn tile_rt_mask(&self) -> u32 {
        self.tile_rt_mask
    }

    pub fn reads_addresses(&self) -> bool {
        self.reads_addresses
    }
}

const _: () = {
    assert!(size_of::<Info>() == 704 && align_of::<Info>() == 8);
    assert!(offset_of!(Info, stage) == 0 && offset_of!(Info, vertex_input_mask) == 4);
    assert!(offset_of!(Info, vertex_input_components) == 8 && offset_of!(Info, buffer_mask) == 24);
    assert!(offset_of!(Info, buffer_size) == 28 && offset_of!(Info, texture_mask) == 152);
    assert!(offset_of!(Info, sampler_mask) == 156 && offset_of!(Info, render_target_mask) == 160);
    assert!(
        offset_of!(Info, inline_sampler_count) == 164
            && offset_of!(Info, inline_sampler_bits) == 168
    );
    assert!(offset_of!(Info, instructions) == 232 && offset_of!(Info, blocks) == 236);
    assert!(offset_of!(Info, phis) == 240 && offset_of!(Info, function_constants) == 248);
    assert!(offset_of!(Info, fb_fetch_mask) == 264 && offset_of!(Info, texture_dim) == 268);
    assert!(
        offset_of!(Info, imageblock_pixel_bytes) == 284
            && offset_of!(Info, imageblock_shared_base) == 288
    );
    assert!(offset_of!(Info, imageblock_min_w) == 292 && offset_of!(Info, imageblock_min_h) == 296);
    assert!(offset_of!(Info, tile_rt_mask) == 300 && offset_of!(Info, tg_buffer_mask) == 304);
    assert!(offset_of!(Info, tg_buffer_size) == 308 && offset_of!(Info, writes_layer) == 432);
    assert!(offset_of!(Info, reads_layer) == 433 && offset_of!(Info, writes_stencil) == 434);
    assert!(
        offset_of!(Info, writes_point_size) == 435 && offset_of!(Info, reads_point_coord) == 436
    );
    assert!(offset_of!(Info, reads_addresses) == 437 && offset_of!(Info, writes_addresses) == 438);
    assert!(offset_of!(Info, arg_resources) == 440 && offset_of!(Info, arg_resource_count) == 696);
};

// SAFETY: air_entry_abi.c consumes a checked binding plan synchronously and
// creates variables in the builder's shader. The original metadata string
// stays in the borrowed LLVM module until the variable name is copied.
unsafe extern "C" {
    fn pectin_air_input_variable<'a>(
        b: Builder<'a>,
        op: InputOp,
        plan: &Plan<'a>,
        name: *const c_char,
    ) -> Def<'a>;
    fn pectin_air_create_output<'a>(
        b: Builder<'a>,
        op: OutputOp,
        plan: &Plan<'a>,
        name: *const c_char,
    ) -> Local<'a>;
    fn pectin_air_store_clip<'a>(b: Builder<'a>, var: Local<'a>, value: Def<'a>, count: u32);
    fn pectin_air_shared_layout(b: Builder<'_>);
}

impl<'a> Builder<'a> {
    pub(crate) fn input(self, op: InputOp, plan: &Plan<'a>) -> Def<'a> {
        let name = match op {
            InputOp::Vertex => c"attr".as_ptr(),
            InputOp::Flat | InputOp::Linear | InputOp::Smooth => {
                plan.name.variable_name().map_or(null(), |s| s.as_ptr())
            }
            _ => null(),
        };
        // SAFETY: The current signature supplied the checked scalar,
        // variable or framebuffer load and the shader owns its result.
        let value = unsafe { pectin_air_input_variable(self, op, plan, name) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn output(self, op: OutputOp, plan: &Plan<'a>) -> Local<'a> {
        let name = plan.name.variable_name().map_or(null(), |s| s.as_ptr());
        // SAFETY: Binding validated the type, location and optional clip
        // length. An absent output never creates a variable.
        let var = unsafe { pectin_air_create_output(self, op, plan, name) };
        assert!(!var.as_ptr().is_null());
        var
    }

    pub(crate) fn store_clip(self, var: Local<'a>, value: Def<'a>, count: u32) {
        // SAFETY: The variable describes a compact clip array. Its declared
        // length excludes any padding lanes in the SSA value.
        unsafe { pectin_air_store_clip(self, var, value, count) };
    }

    pub(crate) fn shared_layout(self) {
        // SAFETY: The current builder owns this shader's layout flags.
        unsafe { pectin_air_shared_layout(self) };
    }
}
