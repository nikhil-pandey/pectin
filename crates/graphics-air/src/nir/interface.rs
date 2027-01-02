//! Mesa shader variables and the translation record shared with the compiler.
//! All native objects belong to the current shader and remain live through
//! the last return store.

use super::{Builder, Def, Local, LocalType};
use crate::air2nir::{pointer::offset::Resource, texture::InlineSamplers};
use core::{
    ffi::{CStr, c_char, c_void},
    mem::offset_of,
    ptr::null,
};

// The AIR entry zeroes the entire record before translating the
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
    pub fn stage(&self) -> i32 {
        self.stage
    }

    pub fn instructions(&self) -> u32 {
        self.instructions
    }

    pub fn inline_sampler_count(&self) -> u32 {
        self.inline_sampler_count
    }

    pub fn buffer_mask(&self) -> u32 {
        self.buffer_mask
    }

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

pub(crate) struct Variable<'a> {
    pub name: Option<&'a CStr>,
    pub kind: LocalType,
    pub width: u32,
    pub location: u32,
}

#[repr(u32)]
pub(crate) enum Interpolation {
    Default = 0,
    Smooth = 1,
    Flat = 2,
    Linear = 3,
}

builders! {
    "pectin_air_";
    center_input(var: Local<'a>, width: u32) -> Def if (1..=4).contains(&width);
    fetch_channel(location: u32, component: u32) -> Def if location < 8 && component < 4;
    sample_id() -> Def;
    sample_mask() -> Def;
    front_face() -> Def;
    vertex_id() -> Def;
    instance_id() -> Def;
    base_instance() -> Def;
    base_vertex() -> Def;
}

// SAFETY: air_entry_abi.c consumes these fields synchronously. Mesa copies
// the optional name from the immutable LLVM module into the current shader.
unsafe extern "C" {
    fn pectin_air_input_variable<'a>(
        b: Builder<'a>,
        name: *const c_char,
        kind: LocalType,
        width: u32,
        location: u32,
        interpolation: Interpolation,
        centroid: bool,
        sample: bool,
    ) -> Local<'a>;
    fn pectin_air_create_output<'a>(
        b: Builder<'a>,
        name: *const c_char,
        kind: LocalType,
        width: u32,
        location: u32,
        second_source: bool,
        clip: bool,
        depth: bool,
    ) -> Local<'a>;
    fn pectin_air_clip_array<'a>(b: Builder<'a>, var: Local<'a>) -> *mut c_void;
    fn pectin_air_store_clip<'a>(b: Builder<'a>, array: *mut c_void, value: Def<'a>, index: u32);
    fn pectin_air_shared_layout(b: Builder<'_>);
}

impl<'a> Builder<'a> {
    pub(crate) fn input_variable(
        self,
        variable: Variable<'_>,
        interpolation: Interpolation,
        centroid: bool,
        sample: bool,
    ) -> Local<'a> {
        let Variable {
            name,
            kind,
            width,
            location,
        } = variable;
        assert!((1..=4).contains(&width));
        // SAFETY: Checked GLSL types and vector width, and a borrowed name
        // that remains readable until Mesa copies it.
        let var = unsafe {
            pectin_air_input_variable(
                self,
                name.map_or(null(), CStr::as_ptr),
                kind,
                width,
                location,
                interpolation,
                centroid,
                sample,
            )
        };
        assert!(!var.as_ptr().is_null());
        var
    }

    pub(crate) fn output_variable(
        self,
        variable: Variable<'_>,
        second_source: bool,
        clip: bool,
        depth: bool,
    ) -> Local<'a> {
        let Variable {
            name,
            kind,
            width,
            location,
        } = variable;
        assert!((1..=if clip { 8 } else { 4 }).contains(&width));
        // SAFETY: Only the clip array can have more than four elements.
        // The shader owns the result until the last return store.
        let var = unsafe {
            pectin_air_create_output(
                self,
                name.map_or(null(), CStr::as_ptr),
                kind,
                width,
                location,
                second_source,
                clip,
                depth,
            )
        };
        assert!(!var.as_ptr().is_null());
        var
    }

    pub(crate) fn store_clip(self, var: Local<'a>, value: Def<'a>, count: u32) {
        assert!((1..=8).contains(&count));
        // SAFETY: Mesa owns the array dereference throughout the stores.
        let array = unsafe { pectin_air_clip_array(self, var) };
        // The declared length excludes any padding lanes in the SSA value.
        for index in 0..count {
            // SAFETY: Each index is in the compact output's declared array.
            unsafe { pectin_air_store_clip(self, array, value, index) };
        }
    }

    pub(crate) fn shared_layout(self) {
        // SAFETY: The current builder owns this shader's layout flags.
        unsafe { pectin_air_shared_layout(self) };
    }
}
