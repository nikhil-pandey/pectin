//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h} and compiler/shader_info.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
//! Adapted from graphics/metal/shaders/recipes.hpp at fa7c578.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
use super::{Ptr, Stage};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};

// Only initialize the two buffer counts and, for compute, the group size.
// Mesa owns the lists, packed fields and remaining stage-specific metadata.
#[repr(C, align(8))]
struct ShaderPrefix {
    _header: [MaybeUninit<u8>; 117],
    ubos: u8,
    _atomic_buffers: MaybeUninit<u8>,
    ssbos: u8,
    _info: [MaybeUninit<u8>; 256],
    workgroup: [u16; 3],
}

#[repr(C)]
struct State {
    _cursor: [MaybeUninit<u64>; 3],
    shader: *mut ShaderPrefix,
    _implementation: MaybeUninit<u64>,
}

#[repr(C, align(8))]
struct Definition {
    _state: [MaybeUninit<u8>; 20],
    channels: u8,
}

const _: () = {
    assert!(size_of::<State>() == 40 && align_of::<State>() == 8);
    assert!(offset_of!(State, shader) == 24);
    assert!(size_of::<ShaderPrefix>() == 384 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, ubos) == 117 && offset_of!(ShaderPrefix, ssbos) == 119);
    assert!(offset_of!(ShaderPrefix, workgroup) == 376);
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, channels) == 20);
};

// SAFETY: native/fixed.c checks the LP64 layouts and exposes the same
// immutable compiler options and generated builders used for all 29 pins.
// The shader owns each variable, instruction and definition until compilation.
unsafe extern "C" {
    static pectin_recipe_options: *const c_void;
    fn nir_builder_init_simple_shader(
        stage: u32,
        options: *const c_void,
        format: *const c_char,
        ...
    ) -> State;
    fn ralloc_size(parent: Ptr, size: usize) -> Ptr;
    fn ralloc_free(parent: Ptr);
    pub(super) static glsl_type_builtin_vec4: u8;
    pub(super) fn glsl_vec_type(width: u32) -> *const c_void;
    pub(super) fn nir_variable_create(
        shader: Ptr,
        mode: u32,
        ty: *const c_void,
        name: *const c_char,
    ) -> Ptr;
    pub(super) fn pectin_recipe_location(variable: Ptr, index: u32, slot: u32, smooth: bool);
    pub(super) fn pectin_recipe_output(variable: Ptr) -> bool;
    pub(super) fn nir_push_if(builder: Ptr, condition: Ptr) -> Ptr;
    pub(super) fn nir_pop_if(builder: Ptr, branch: Ptr);
    pub(super) fn nir_build_alu1(builder: Ptr, op: u32, x: Ptr) -> Ptr;
    pub(super) fn nir_build_alu2(builder: Ptr, op: u32, x: Ptr, y: Ptr) -> Ptr;
    pub(super) fn nir_build_alu3(builder: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr) -> Ptr;
    pub(super) fn nir_build_alu4(builder: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr, w: Ptr) -> Ptr;
    pub(super) fn nir_tex_instr_create(shader: Ptr, sources: u32) -> Ptr;
    pub(super) fn pectin_recipe_texture(instruction: Ptr, coord: Ptr) -> Ptr;
    pub(super) fn nir_def_init(instruction: Ptr, def: Ptr, components: u32, bits: u32);
    pub(super) fn nir_builder_instr_insert(builder: Ptr, instruction: Ptr);
    pub(super) fn pectin_recipe_load_ubo(
        builder: Ptr,
        size: u32,
        index: Ptr,
        address: Ptr,
        offset: u32,
        bytes: u32,
    ) -> Ptr;
    pub(super) fn pectin_recipe_load_ssbo(builder: Ptr, index: Ptr, address: Ptr) -> Ptr;
    pub(super) fn pectin_recipe_store_ssbo(builder: Ptr, value: Ptr, index: Ptr, offset: Ptr);
    pub(super) safe static pectin_recipe_load_var: unsafe extern "C" fn(Ptr, Ptr) -> Ptr;
    pub(super) safe static pectin_recipe_store_var: unsafe extern "C" fn(Ptr, Ptr, Ptr, u32);
    pub(super) safe static pectin_recipe_channel: unsafe extern "C" fn(Ptr, Ptr, u32) -> Ptr;
    pub(super) safe static pectin_recipe_load_global_invocation_id:
        unsafe extern "C" fn(Ptr, u32) -> Ptr;
    pub(super) safe static pectin_recipe_imm_vec4:
        unsafe extern "C" fn(Ptr, f32, f32, f32, f32) -> Ptr;
    pub(super) safe static pectin_recipe_imm_float: unsafe extern "C" fn(Ptr, f32) -> Ptr;
    pub(super) safe static pectin_recipe_imm_int: unsafe extern "C" fn(Ptr, i32) -> Ptr;
    pub(super) safe static pectin_recipe_fmul_imm: unsafe extern "C" fn(Ptr, Ptr, f64) -> Ptr;
    pub(super) safe static pectin_recipe_iadd_imm: unsafe extern "C" fn(Ptr, Ptr, u64) -> Ptr;
    pub(super) safe static pectin_recipe_iand_imm: unsafe extern "C" fn(Ptr, Ptr, u64) -> Ptr;
    pub(super) safe static pectin_recipe_ine_imm: unsafe extern "C" fn(Ptr, Ptr, u64) -> Ptr;
    pub(super) safe static pectin_recipe_ishl_imm: unsafe extern "C" fn(Ptr, Ptr, u32) -> Ptr;
    pub(super) safe static pectin_recipe_ushr_imm: unsafe extern "C" fn(Ptr, Ptr, u32) -> Ptr;
}

/// # Safety
/// Hold a GLSL singleton reference and consume the shader exactly once
/// after the last builder operation. Mesa's ralloc tree owns both pointers.
pub(super) unsafe fn begin(
    stage: Stage,
    name: &CStr,
    ubos: u32,
    ssbos: u32,
    width: u32,
) -> (Ptr, Ptr) {
    let id = match stage {
        Stage::Vertex => 0,
        Stage::Fragment => 4,
        Stage::Compute => 5,
    };
    // SAFETY: Mesa formats the name synchronously and initializes the
    // returned builder. Only the new, exclusive root receives these writes.
    unsafe {
        let state = nir_builder_init_simple_shader(
            id,
            pectin_recipe_options,
            c"%s".as_ptr(),
            name.as_ptr(),
        );
        let shader = state.shader;
        (*shader).ubos = ubos as u8;
        (*shader).ssbos = ssbos as u8;
        if stage == Stage::Compute {
            (*shader).workgroup = [width as u16, 1, 1];
        }
        let builder = ralloc_size(shader.cast(), size_of::<State>());
        if builder.is_null() {
            ralloc_free(shader.cast());
        }
        assert!(!builder.is_null());
        builder.cast::<State>().write(state);
        (builder, shader.cast())
    }
}

/// # Safety
/// Supply a definition of a live shader.
pub(super) unsafe fn channels(def: Ptr) -> u32 {
    // SAFETY: The definition is initialized, including its vector width.
    unsafe { (*def.cast::<Definition>()).channels.into() }
}
