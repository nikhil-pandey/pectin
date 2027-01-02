//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}
//! and src/compiler/shader_info.h.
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
    pub(super) fn nir_push_if(builder: Ptr, condition: Ptr) -> Ptr;
    pub(super) fn nir_pop_if(builder: Ptr, branch: Ptr);
    pub(super) fn nir_build_alu1(builder: Ptr, op: u32, x: Ptr) -> Ptr;
    pub(super) fn nir_build_alu2(builder: Ptr, op: u32, x: Ptr, y: Ptr) -> Ptr;
    pub(super) fn nir_build_alu3(builder: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr) -> Ptr;
    pub(super) fn nir_build_alu4(builder: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr, w: Ptr) -> Ptr;
    pub(super) fn nir_tex_instr_create(shader: Ptr, sources: u32) -> Ptr;
    safe static pectin_recipe_tex_src_for_ssa: unsafe extern "C" fn(u32, Ptr) -> TextureSource;
    pub(super) fn nir_def_init(instruction: Ptr, def: Ptr, components: u32, bits: u32);
    pub(super) fn nir_builder_instr_insert(builder: Ptr, instruction: Ptr);
    safe static pectin_recipe_load_ubo:
        unsafe extern "C" fn(Ptr, u32, u32, Ptr, Ptr, UboLoad) -> Ptr;
    safe static pectin_recipe_load_ssbo:
        unsafe extern "C" fn(Ptr, u32, u32, Ptr, Ptr, SsboLoad) -> Ptr;
    safe static pectin_recipe_store_ssbo:
        unsafe extern "C" fn(Ptr, Ptr, Ptr, Ptr, SsboStore) -> Ptr;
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

// The standalone tool shares no runtime state with the AIR compiler.
// Read only the initialized data words of a newly created variable.
#[repr(C)]
struct VariablePrefix {
    _node_type_name: [MaybeUninit<u64>; 4],
    mode_and_flags: u32,
    qualifiers: u16,
    _attributes: [MaybeUninit<u8>; 30],
    location: i32,
    _index: MaybeUninit<u32>,
    driver_location: u32,
}

const _: () = {
    assert!(offset_of!(VariablePrefix, mode_and_flags) == 32);
    assert!(offset_of!(VariablePrefix, qualifiers) == 36);
    assert!(offset_of!(VariablePrefix, location) == 68);
    assert!(offset_of!(VariablePrefix, driver_location) == 76);
};

/// # Safety
/// Own a fresh input or output on the shader being built.
pub(super) unsafe fn set_location(variable: Ptr, index: u32, slot: u32, smooth: bool) {
    let variable = variable.cast::<VariablePrefix>();
    // SAFETY: The checked LP64 layout stores interpolation in bits 39–41
    // of the data prefix. Preserve all adjacent flags and component bits.
    unsafe {
        (*variable).driver_location = index;
        (*variable).location = slot as i32;
        if smooth {
            (*variable).qualifiers = ((*variable).qualifiers & !(7 << 7)) | (1 << 7);
        }
    }
}

/// # Safety
/// Retain the initialized shader variable through this mode check.
pub(super) unsafe fn is_output(variable: Ptr) -> bool {
    // SAFETY: The low 26 bits are the variable mode, followed by six flags.
    unsafe { (*variable.cast::<VariablePrefix>()).mode_and_flags & ((1 << 26) - 1) == 1 << 3 }
}

#[repr(C)]
struct TextureSource([MaybeUninit<u64>; 5]);

#[repr(C)]
struct TexturePrefix {
    _instruction: [MaybeUninit<u64>; 4],
    definition: [MaybeUninit<u64>; 3],
    dimension: u32,
    destination: u8,
    opcode: u32,
    sources: *mut TextureSource,
    _count: MaybeUninit<u32>,
    coordinates: u32,
}

const _: () = {
    assert!(size_of::<TextureSource>() == 40 && align_of::<TextureSource>() == 8);
    assert!(offset_of!(TexturePrefix, definition) == 32);
    assert!(
        offset_of!(TexturePrefix, dimension) == 56 && offset_of!(TexturePrefix, destination) == 60
    );
    assert!(offset_of!(TexturePrefix, opcode) == 64 && offset_of!(TexturePrefix, sources) == 72);
    assert!(offset_of!(TexturePrefix, coordinates) == 84);
};

/// # Safety
/// Supply a fresh, detached texture instruction with one free source
/// and two coordinate lanes in the same shader. Initialize its result once.
pub(super) unsafe fn texture_result(instruction: Ptr, coord: Ptr) -> Ptr {
    let texture = instruction.cast::<TexturePrefix>();
    // SAFETY: Mesa owns the single source. Its inline constructor sets
    // the coordinate source kind, SSA definition and use-list links.
    unsafe {
        (*texture).opcode = 0; // nir_texop_tex
        (*texture).dimension = 1; // GLSL_SAMPLER_DIM_2D
        (*texture)
            .sources
            .write(pectin_recipe_tex_src_for_ssa(0, coord));
        (*texture).coordinates = 2;
        (*texture).destination = 160; // nir_type_float32
        (&raw mut (*texture).definition).cast()
    }
}

// Mesa generates these three by-value index records with a leading
// reserved integer. Unspecified indices are zero in every recipe.
#[repr(C)]
#[derive(Default)]
struct UboLoad {
    _reserved: i32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    range_base: u32,
    range: u32,
}

#[repr(C)]
#[derive(Default)]
struct SsboLoad {
    _reserved: i32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    offset_shift: u32,
}

#[repr(C)]
#[derive(Default)]
struct SsboStore {
    _reserved: i32,
    write_mask: u32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    offset_shift: u32,
}

const _: () = {
    assert!(size_of::<UboLoad>() == 24 && align_of::<UboLoad>() == 4);
    assert!(offset_of!(UboLoad, align_mul) == 8 && offset_of!(UboLoad, range_base) == 16);
    assert!(offset_of!(UboLoad, range) == 20);
    assert!(size_of::<SsboLoad>() == 20 && align_of::<SsboLoad>() == 4);
    assert!(offset_of!(SsboLoad, align_mul) == 8);
    assert!(size_of::<SsboStore>() == 24 && align_of::<SsboStore>() == 4);
    assert!(offset_of!(SsboStore, write_mask) == 4 && offset_of!(SsboStore, align_mul) == 12);
};

/// # Safety
/// Supply live operands in this builder's shader. The offset must
/// be aligned to the selected width of 32-bit components.
pub(super) unsafe fn load_ubo(
    builder: Ptr,
    width: u32,
    index: Ptr,
    address: Ptr,
    offset: u32,
) -> Ptr {
    let bytes = width * 4;
    let indices = UboLoad {
        align_mul: bytes,
        range_base: offset,
        range: bytes,
        ..UboLoad::default()
    };
    // SAFETY: The detached recipe reads exactly this range of the UBO.
    unsafe { pectin_recipe_load_ubo(builder, width, 32, index, address, indices) }
}

/// # Safety
/// Supply live operands in this shader for a single aligned 32-bit load.
pub(super) unsafe fn load_ssbo(builder: Ptr, index: Ptr, address: Ptr) -> Ptr {
    let indices = SsboLoad {
        align_mul: 4,
        ..SsboLoad::default()
    };
    // SAFETY: The recipe accesses one 32-bit word.
    unsafe { pectin_recipe_load_ssbo(builder, 1, 32, index, address, indices) }
}

/// # Safety
/// Supply live operands in this shader for a single aligned 32-bit store.
pub(super) unsafe fn store_ssbo(builder: Ptr, value: Ptr, index: Ptr, address: Ptr) {
    let indices = SsboStore {
        write_mask: 1,
        align_mul: 4,
        ..SsboStore::default()
    };
    // SAFETY: The recipe writes the sole lane of the scalar definition.
    unsafe { pectin_recipe_store_ssbo(builder, value, index, address, indices) };
}
