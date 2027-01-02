//! Mesa shader variables and the translation record shared with the compiler.
//! All native objects belong to the current shader and remain live through
//! the last return store.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder_opcodes_h.py}.
//! Copyright © 2014 Connor Abbott, © 2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{Builder, Def, Local, LocalType};
use crate::air2nir::{pointer::offset::Resource, texture::InlineSamplers};
use core::{
    ffi::{CStr, c_char, c_void},
    mem::{MaybeUninit, offset_of},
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
    /// The synthetic compiler fixtures supply only threadgroup and tile metadata.
    #[cfg(feature = "compiler-test")]
    pub fn compute_fixture(buffers: u32, base: u32, pixel_bytes: u32) -> Self {
        Self {
            tg_buffer_mask: buffers,
            imageblock_shared_base: base,
            imageblock_pixel_bytes: pixel_bytes,
            // SAFETY: As on AIR entry, zero initializes only integer, boolean
            // and fixed-array fields, including the empty binding table.
            ..unsafe { core::mem::zeroed() }
        }
    }

    /// Set the complete cache record for a depth-only render pipeline.
    ///
    /// # Safety
    /// Supply an exclusive writable slot, including its native padding.
    pub unsafe fn empty_fragment(slot: *mut Self) {
        // SAFETY: Zero initializes every flag, integer and resource entry.
        // The checked Mesa fragment stage is the only nonzero field.
        unsafe {
            slot.write_bytes(0, 1);
            (*slot).stage = 4;
        }
    }

    pub fn writes_layer(&self) -> bool {
        self.writes_layer
    }

    pub fn writes_point_size(&self) -> bool {
        self.writes_point_size
    }

    pub fn reads_point_coord(&self) -> bool {
        self.reads_point_coord
    }

    pub fn vertex_input_mask(&self) -> u32 {
        self.vertex_input_mask
    }

    pub fn render_target_mask(&self) -> u32 {
        self.render_target_mask
    }

    pub fn writes_stencil(&self) -> bool {
        self.writes_stencil
    }

    pub fn fb_fetch_mask(&self) -> u32 {
        self.fb_fetch_mask
    }

    pub fn has_argument_resources(&self) -> bool {
        self.arg_resource_count != 0
    }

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

    pub fn inline_sampler_bits(&self) -> &[u64; 8] {
        &self.inline_sampler_bits
    }

    pub fn texture_dimensions(&self) -> &[u8; 16] {
        &self.texture_dim
    }

    pub fn imageblock_minimum(&self) -> (u32, u32) {
        (self.imageblock_min_w, self.imageblock_min_h)
    }

    pub fn imageblock_shared_base(&self) -> u32 {
        self.imageblock_shared_base
    }

    pub fn writes_addresses(&self) -> bool {
        self.writes_addresses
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

type Ptr = *mut c_void;
type Type = *const c_void;
const INPUT: u32 = 4;
const OUTPUT: u32 = 8;

// The location and output index are full words. Clang packs interpolation
// across bytes 36 and 37 of the zeroed variable on both target architectures.
#[repr(C, align(8))]
struct VariablePrefix {
    _links_and_mode: [MaybeUninit<u8>; 35],
    input_flags: u8,
    qualifiers: u16,
    _resource: [MaybeUninit<u8>; 22],
    index: u32,
    _binding: MaybeUninit<u32>,
    location: i32,
}

const _: () = {
    assert!(cfg!(target_endian = "little"));
    assert!(size_of::<VariablePrefix>() == 72 && align_of::<VariablePrefix>() == 8);
    assert!(offset_of!(VariablePrefix, input_flags) == 35);
    assert!(offset_of!(VariablePrefix, qualifiers) == 36);
    assert!(offset_of!(VariablePrefix, index) == 60);
    assert!(offset_of!(VariablePrefix, location) == 68);
};

indices!(TileLoad, 12, base: i32 => 4, component: u32 => 8);

// A definition follows the instruction header in dereferences and constants.
#[repr(C)]
pub(super) struct Instruction {
    _header: [core::mem::MaybeUninit<u64>; 4],
    def: [core::mem::MaybeUninit<u64>; 3],
}

#[repr(C)]
struct ScalarConstant {
    instruction: Instruction,
    word: u32,
    _padding: core::mem::MaybeUninit<u32>,
}

const _: () = {
    assert!(size_of::<Instruction>() == 56 && align_of::<Instruction>() == 8);
    assert!(offset_of!(Instruction, def) == 32);
    assert!(size_of::<ScalarConstant>() == 64 && align_of::<ScalarConstant>() == 8);
    assert!(offset_of!(ScalarConstant, instruction) == 0 && offset_of!(ScalarConstant, word) == 56);
};

// SAFETY: air_math_abi.c checks layouts and exposes generated builders and
// inline helpers. The shader owns its variables and copies the optional names.
// Read the addresses of Mesa's immutable type singletons without copying them.
unsafe extern "C" {
    static glsl_type_builtin_uint: u8;
    static glsl_type_builtin_float: u8;
    pub(super) safe static pectin_air_inline_shader_get_entrypoint:
        unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_air_vector_type: unsafe extern "C" fn(LocalType, u32) -> Type;
    fn glsl_array_type(element: Type, length: u32, stride: u32) -> Type;
    fn nir_variable_create<'a>(shader: Ptr, mode: u32, ty: Type, name: *const c_char) -> Local<'a>;
    fn nir_local_variable_create<'a>(
        implementation: Ptr,
        ty: Type,
        name: *const c_char,
    ) -> Local<'a>;
    fn nir_load_const_instr_create(shader: Ptr, width: u32, bits: u32) -> *mut ScalarConstant;
    fn nir_builder_instr_insert(builder: Builder<'_>, instruction: Ptr);
    pub(super) safe static pectin_air_inline_build_deref_var:
        for<'a> unsafe extern "C" fn(Builder<'a>, Ptr) -> *mut Instruction;
    safe static pectin_air_inline_build_deref_array_imm:
        unsafe extern "C" fn(Builder<'_>, *mut Instruction, i64) -> Ptr;
    pub(super) safe static pectin_air_inline_store_deref:
        for<'a> unsafe extern "C" fn(Builder<'a>, Ptr, Def<'a>, u32);
    safe static pectin_air_build_load_tlb_color_brcm:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, u32, Def<'a>, TileLoad) -> Def<'a>;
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
        unsafe {
            let ty = pectin_air_vector_type(kind, width);
            let var = nir_variable_create(
                self.shader_ptr(),
                INPUT,
                ty,
                name.map_or(null(), CStr::as_ptr),
            );
            assert!(!var.as_ptr().is_null());
            let data = var.as_ptr().cast::<VariablePrefix>();
            (*data).location = location as i32;
            if !matches!(interpolation, Interpolation::Default) {
                (*data).qualifiers =
                    ((*data).qualifiers & !(7 << 7)) | ((interpolation as u16) << 7);
            }
            (*data).input_flags =
                ((*data).input_flags & !0x30) | (u8::from(centroid) << 4) | (u8::from(sample) << 5);
            var
        }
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
        unsafe {
            let ty = if clip {
                glsl_array_type((&raw const glsl_type_builtin_float).cast(), width, 0)
            } else {
                pectin_air_vector_type(kind, width)
            };
            let var = nir_variable_create(
                self.shader_ptr(),
                OUTPUT,
                ty,
                name.map_or(null(), CStr::as_ptr),
            );
            assert!(!var.as_ptr().is_null());
            let data = var.as_ptr().cast::<VariablePrefix>();
            (*data).location = location as i32;
            (*data).index = u32::from(second_source);
            if clip {
                (*data).qualifiers |= 1 << 12; // compact
                self.clip_width(width);
            }
            if depth {
                self.depth_output();
            }
            var
        }
    }

    pub(crate) fn store_clip(self, var: Local<'a>, value: Def<'a>, count: u32) {
        assert!((1..=8).contains(&count));
        // SAFETY: Mesa owns the array dereference throughout the stores.
        let array = unsafe { pectin_air_inline_build_deref_var(self, var.as_ptr()) };
        // The declared length excludes any padding lanes in the SSA value.
        for index in 0..count {
            // SAFETY: Each index is in the compact output's declared array.
            unsafe {
                let element = pectin_air_inline_build_deref_array_imm(self, array, index.into());
                pectin_air_inline_store_deref(self, element, self.channel(value, index), 1);
            }
        }
    }

    pub(crate) fn center_input(self, var: Local<'a>, width: u32) -> Def<'a> {
        assert!((1..=4).contains(&width));
        // SAFETY: Mesa keeps this dereference and its embedded definition
        // live through interpolation. The offset follows it in shader order.
        let def = unsafe {
            let deref = pectin_air_inline_build_deref_var(self, var.as_ptr());
            Def((&raw mut (*deref).def).cast(), self.1)
        };
        self.interp_deref_at_offset(width, 32, def, self.imm_vec2(0.0, 0.0))
    }

    pub(crate) fn fetch_channel(self, location: u32, component: u32) -> Def<'a> {
        assert!(location < 8 && component < 4);
        let indices = TileLoad {
            component,
            ..TileLoad::default()
        };
        // SAFETY: The color target and its component are both in range.
        let value = unsafe {
            pectin_air_build_load_tlb_color_brcm(
                self,
                1,
                32,
                self.imm_int(location as i32),
                indices,
            )
        };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn local(self, kind: LocalType, width: u32, name: &'static CStr) -> Local<'a> {
        assert!(matches!(width, 1..=4 | 8 | 16));
        // SAFETY: Resolve the shader's entry point as the original arithmetic
        // path does. The checked type and name remain live through allocation.
        let var = unsafe {
            let entry = pectin_air_inline_shader_get_entrypoint(self.shader_ptr());
            let ty = pectin_air_vector_type(kind, width);
            nir_local_variable_create(entry, ty, name.as_ptr())
        };
        assert!(!var.as_ptr().is_null());
        var
    }

    pub(super) fn phi_local(self, width: u32, kind: LocalType, name: &CStr) -> Option<Local<'a>> {
        if !(1..=16).contains(&width) {
            return None;
        }
        // SAFETY: The checked type must exist before creating a shader-owned local.
        unsafe {
            let ty = pectin_air_vector_type(kind, width);
            if ty.is_null() {
                return None;
            }
            nir_local_variable_create(self.implementation(), ty, name.as_ptr()).optional()
        }
    }

    pub(super) fn private_array(self, words: u32, name: &CStr) -> Local<'a> {
        self.uint_array(words, 4, name)
    }

    pub(super) fn uint_array(self, words: u32, stride: u32, name: &CStr) -> Local<'a> {
        assert!(matches!(stride, 0 | 4));
        assert!((1..=4096).contains(&words));
        // SAFETY: This implementation owns a nonempty, bounded uint array.
        unsafe {
            let ty = glsl_array_type((&raw const glsl_type_builtin_uint).cast(), words, stride);
            nir_local_variable_create(self.implementation(), ty, name.as_ptr())
        }
    }

    /// # Safety
    /// Supply a private array and an index below its length.
    pub(super) unsafe fn store_constant(self, var: Local<'a>, index: u32, word: u32) {
        // SAFETY: Both dereferences belong to this shader. Emit a new
        // variable dereference before each array index as in the C translator.
        unsafe {
            let array = pectin_air_inline_build_deref_var(self, var.as_ptr());
            let element = pectin_air_inline_build_deref_array_imm(self, array, index.into());
            pectin_air_inline_store_deref(self, element, self.imm_int(word as i32), 1);
        }
    }

    pub(super) fn base_constant(self) -> Def<'a> {
        // SAFETY: Mesa allocates one eight-byte value following the header.
        // This distinct constant is patched after tile allocation.
        unsafe {
            let constant = nir_load_const_instr_create(self.shader_ptr(), 1, 32);
            (*constant).word = 0;
            nir_builder_instr_insert(self, constant.cast());
            Def((&raw mut (*constant).instruction.def).cast(), self.1)
        }
    }
}

impl Def<'_> {
    /// # Safety
    /// Use only the result of base_constant before the first lowering pass.
    pub(super) unsafe fn set_base(self, offset: u32) {
        // SAFETY: The shader owns the original, unmodified scalar instruction.
        unsafe { (*self.instruction().cast::<ScalarConstant>()).word = offset };
    }
}
