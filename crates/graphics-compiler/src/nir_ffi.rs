//! The compiler selects the live stage and lowering context. Mesa's
//! instruction and intrinsic walks share V3D's Rust traversal and validation hooks.
//!
//! Adapted from Mesa 26.3.2 src/compiler/nir/nir.h and nir_builder.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Mesa src/compiler/shader_info.h, Copyright © 2016 Intel Corporation.
//! Mesa src/compiler/glsl_types.h, Copyright © 2009 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
#![allow(
    unsafe_code,
    reason = "Borrow live shader and builder records from Mesa"
)]

use crate::sampling_nir::{Alu, lower};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use pectin_graphics_v3d::compiler::NirPass;
pub(crate) use pectin_graphics_v3d::compiler::traversal::{
    create_builder, first_instruction, functions, instructions, next_instruction, start_block,
};

type Ptr = *mut c_void;

#[repr(C, align(8))]
pub(crate) struct ShaderPrefix {
    _header: [MaybeUninit<u8>; 116],
    textures: u8,
    _resource_counts: [MaybeUninit<u8>; 3],
    images: u8,
    _binding_masks: [MaybeUninit<u8>; 23],
    pub(crate) outputs_written: u64,
    _usage: [MaybeUninit<u8>; 212],
    pub(crate) shared: u32,
    _flags: [MaybeUninit<u8>; 8],
    pub(crate) workgroup: [u16; 3],
    _subgroups: [MaybeUninit<u8>; 18],
    inline_and_clip: u8,
    _flags_and_sizes: [MaybeUninit<u8>; 4],
    memory: u8,
    _remaining_flags: [MaybeUninit<u8>; 10],
    pub(crate) fragment_flags: u8,
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 424 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, textures) == 116 && offset_of!(ShaderPrefix, images) == 120);
    assert!(offset_of!(ShaderPrefix, outputs_written) == 144);
    assert!(offset_of!(ShaderPrefix, inline_and_clip) == 400);
    assert!(offset_of!(ShaderPrefix, memory) == 405);
    assert!(offset_of!(ShaderPrefix, fragment_flags) == 416);
    assert!(offset_of!(ShaderPrefix, shared) == 364);
    assert!(offset_of!(ShaderPrefix, workgroup) == 376);
};

// SAFETY: compiler_abi.c exports the inline GLSL accessors. The shader
// owns the interned type object through all uses of its layout.
unsafe extern "C" {
    pub(crate) safe static pectin_glsl_vector_type: unsafe extern "C" fn(u32, u32) -> *const c_void;
    pub(crate) safe static pectin_glsl_vector_elements: unsafe extern "C" fn(*const c_void) -> u32;
    pub(crate) safe static pectin_glsl_bit_size: unsafe extern "C" fn(*const c_void) -> u32;
}

/// # Safety
/// Lend the immutable GLSL type of a live shader input.
pub(crate) unsafe fn glsl_base_type(ty: *const c_void) -> u8 {
    // SAFETY: Mesa packs the eight-bit base_type immediately after the
    // 32-bit GL enum. The native header checks this prefix and GLSL_TYPE_FLOAT.
    unsafe { *ty.cast::<u8>().add(4) }
}

/// # Safety
/// The translator exclusively owns a vertex graph that just acquired
/// its position output. Retain that variable for the life of the graph.
pub(crate) unsafe fn mark_position(shader: Ptr) {
    // SAFETY: VARYING_BIT_POS is bit zero of the verified 64-bit mask.
    unsafe { (*shader.cast::<ShaderPrefix>()).outputs_written |= 1 };
}

/// # Safety
/// Retain the private translated or restored shader while inspecting it.
pub(crate) unsafe fn writes_memory(shader: Ptr) -> bool {
    // SAFETY: Clang places shader_info.writes_memory at bit 2 of byte
    // 405 on both targets. Read only this flag from the completed graph.
    unsafe { (*shader.cast::<ShaderPrefix>()).memory & 4 != 0 }
}

/// # Safety
/// Retain the live, immutable Mesa compute template.
pub(crate) unsafe fn shared(shader: Ptr) -> u32 {
    // SAFETY: The adapter asserts the field offset and width.
    unsafe { (*shader.cast::<ShaderPrefix>()).shared }
}

// SAFETY: Mesa nir.h and ralloc.h. A clone with no parent is a new root
// and must be released once after all users of that graph have returned.
unsafe extern "C" {
    fn nir_convert_to_lcssa(shader: Ptr, skip_invariants: bool, skip_bool_invariants: bool)
    -> bool;
    fn nir_divergence_analysis(shader: Ptr);
    pub(crate) fn nir_variable_create(
        shader: Ptr,
        mode: u32,
        ty: *const c_void,
        name: *const core::ffi::c_char,
    ) -> Ptr;
    pub(crate) fn nir_shader_clone(parent: Ptr, shader: Ptr) -> Ptr;
    pub(crate) fn ralloc_free(shader: Ptr);
}

/// # Safety
/// Own the private compute clone and finish all outstanding walks before
/// this pass. Only fixed-point optimizations contribute to the next round.
pub(crate) unsafe fn cleanup_shader(
    shader: Ptr,
    pass: crate::compiler::variant::CleanupPass,
) -> bool {
    use crate::compiler::variant::CleanupPass::*;
    use pectin_graphics_v3d::compiler::NirOptimization as Optimize;
    // SAFETY: Each operation is synchronous. LCSSA conversion and divergence
    // analysis run directly after the optimization loop, as in the original.
    unsafe {
        let (optimization, report) = match pass {
            LowerVarsToSsa => (Optimize::LowerVariables, false),
            CopyPropagation => (Optimize::CopyPropagation, true),
            RemovePhis => (Optimize::RemovePhis, true),
            ConstantFolding => (Optimize::ConstantFolding, true),
            DeadControlFlow => (Optimize::DeadControlFlow, true),
            DeadCode => (Optimize::EliminateDeadCode, true),
            Algebraic => (Optimize::Algebraic, false),
            ConvertToLcssa => {
                nir_convert_to_lcssa(shader, true, true);
                return false;
            }
            DivergenceAnalysis => {
                nir_divergence_analysis(shader);
                return false;
            }
            RemoveDeadVariables => (Optimize::RemoveDeadTemporaries, false),
            LowerReturns => (Optimize::LowerReturns, false),
        };
        optimization.run(shader) && report
    }
}

/// # Safety
/// Supply a live shader at a validation boundary, with no active cursor.
pub(crate) unsafe fn validate(shader: Ptr, label: &core::ffi::CStr) {
    // SAFETY: Mesa selects its debug validator or inline no-op in nir.h.
    unsafe extern "C" {
        safe static pectin_sample_inline_validate_shader:
            unsafe extern "C" fn(Ptr, *const core::ffi::c_char);
    }
    // SAFETY: The shader and label remain live for this synchronous call.
    unsafe { pectin_sample_inline_validate_shader(shader, label.as_ptr()) }
}

/// # Safety
/// Own a private render graph after resource lowering. Keep the selected
/// stage and label live for synchronous Mesa validation.
pub(crate) unsafe fn validate_render(shader: Ptr, label: &core::ffi::CStr) {
    let info = shader.cast::<ShaderPrefix>();
    // SAFETY: The native header checks both byte offsets. The lowerer
    // removed all uses of the source stage's texture and image bindings.
    unsafe {
        (*info).textures = 0;
        (*info).images = 0;
        validate(shader, label);
    }
}

/// # Safety
/// Borrow the live, prepared vertex graph before it transfers to V3D.
pub(crate) unsafe fn clip_distances(shader: Ptr) -> u8 {
    // SAFETY: Clang packs num_inlinable_uniforms in bits 0–3 and
    // clip_distance_array_size in bits 4–7 on both target architectures.
    unsafe { (*shader.cast::<ShaderPrefix>()).inline_and_clip >> 4 }
}

// SAFETY: compiler_abi.c exports the inline shader entry point accessor
// and verifies the metadata type. The implementation remains Mesa-owned.
unsafe extern "C" {
    pub(crate) safe static pectin_sample_inline_shader_get_entrypoint:
        unsafe extern "C" fn(Ptr) -> Ptr;
    pub(crate) safe static pectin_nir_control_flow: u32;
    pub(crate) fn nir_progress(progress: bool, implementation: Ptr, preserved: u32) -> bool;
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Fragment = 1,
    Vertex = 2,
    Xr = 8,
    Point = 9,
    Base = 10,
}

pub(crate) type Open = unsafe extern "C" fn(Ptr, Kind, &mut MaybeUninit<Pass>);

#[repr(C)]
pub(crate) struct Pass {
    shader: Ptr,
    pub(crate) context: *const c_void,
}

const _: () = {
    assert!(size_of::<Pass>() == 16 && align_of::<Pass>() == 8);
    assert!(offset_of!(Pass, shader) == 0 && offset_of!(Pass, context) == 8);
};

impl Pass {
    /// # Safety
    /// Supply a private clone for a complete intrinsic traversal.
    pub(crate) unsafe fn intrinsics(shader: Ptr) -> Self {
        Self {
            shader,
            context: core::ptr::null(),
        }
    }

    /// # Safety
    /// Only operate on an intrinsic pass. Each visit may use the builder
    /// for the current function, edit the instruction, and return progress.
    /// No builder or instruction handle may escape its visit.
    pub(crate) unsafe fn run(self, mut visit: impl for<'a> FnMut(Alu<'a>, Ptr) -> bool) -> bool {
        // SAFETY: Each function owns a fresh builder and visits only linked
        // intrinsics. The builder borrow expires before the next instruction.
        unsafe {
            NirPass::Intrinsics.run(self.shader, |builder, instruction| {
                visit(Alu::borrow(builder), instruction)
            })
        }
    }
}

/// # Safety
/// The render job must own the selected shader and its stage tables
/// exclusively. Interpret context only as the selected kind's table.
pub(crate) unsafe fn begin(open: Open, job: Ptr, kind: Kind) -> Pass {
    let mut pass = MaybeUninit::uninit();
    // SAFETY: The matching adapter supplies the two original pointers.
    unsafe {
        open(job, kind, &mut pass);
        pass.assume_init()
    }
}

/// # Safety
/// The requested texture stage must own a private clone and an initialized
/// lowering context, retained exclusively through the entire traversal.
pub(crate) unsafe fn textures(open: Open, job: Ptr, kind: Kind) -> bool {
    // SAFETY: Texture stages supply the matching lowering context for
    // the same acquisition, consumed by this single traversal.
    unsafe {
        let pass = begin(open, job, kind);
        lower::run(pass.shader, &*pass.context.cast())
    }
}
