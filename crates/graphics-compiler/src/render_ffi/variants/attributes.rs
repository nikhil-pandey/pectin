//! Point size and stencil output handling from native/attribute_pass.h at 59a2309a.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}, Copyright © 2014 Connor Abbott,
//! © 2014-2015 Broadcom. src/compiler/shader_info.h, Copyright © 2016 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

#[cfg(native_attribute_test)]
pub(super) mod reference;

use super::Scratch;
use crate::nir_ffi::{
    ShaderPrefix, nir_progress, pectin_glsl_bit_size, pectin_glsl_vector_elements,
    pectin_nir_control_flow, pectin_sample_inline_shader_get_entrypoint,
};
use crate::render::attributes::{Output, stencil_output};
use crate::sampling_nir::{
    Alu, Def, Pred,
    imageblock::{pectin_ib_f2f32, pectin_ib_load_var, pectin_ib_store_var},
    instruction::{pectin_sample_inline_after_impl, pectin_sample_inline_builder_at},
};
use core::ffi::c_void;
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler::{
    Builder, NirOptimization, make_temporary, shader_outputs, variable_type,
};

// Locations and modes checked against Mesa by compiler_abi.c.
const OUTPUT: u32 = 1 << 3;
const POSITION: u32 = 0;
const POINT_SIZE: u32 = 12;
const STENCIL: u32 = 1;
const SAMPLE_MASK: i32 = 3;

// SAFETY: Mesa nir.h and glsl_types.h. The native adapter exports the
// inline operations and verifies the stage data and definition layouts.
unsafe extern "C" {
    fn nir_find_variable_with_location(shader: Scratch, mode: u32, location: u32) -> Scratch;
    fn nir_fixup_deref_modes(shader: Scratch) -> bool;
    safe static pectin_glsl_is_scalar: unsafe extern "C" fn(*const c_void) -> bool;
    safe static pectin_ib_f2fN:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, u32) -> Option<Def<'a>>;
    safe static pectin_ib_demote_if: unsafe extern "C" fn(Alu<'_>, Pred<'_>) -> Scratch;
}

/// # Safety
/// Supply a live shader and retain the result until its final access.
unsafe fn find(shader: Scratch, location: u32) -> Option<NonNull<c_void>> {
    // SAFETY: Select a single shader output mode for this stage.
    NonNull::new(unsafe { nir_find_variable_with_location(shader, OUTPUT, location) })
}

/// # Safety
/// Retain this private shader through the last use of the builder.
unsafe fn at_exit(shader: Scratch) -> Builder {
    // SAFETY: The selected clone has a single materialized entry point.
    unsafe {
        let entry = pectin_sample_inline_shader_get_entrypoint(shader);
        pectin_sample_inline_builder_at(pectin_sample_inline_after_impl(entry))
    }
}

/// # Safety
/// Borrow a linked variable belonging to the builder's active shader.
pub(super) unsafe fn load<'a>(alu: Alu<'a>, output: Scratch) -> Def<'a> {
    // SAFETY: The load inserts its SSA definition at the active cursor.
    unsafe {
        let value = pectin_ib_load_var(alu.nir, output).expect("attribute load");
        Def::from_raw(value.as_ptr()).expect("attribute definition")
    }
}

/// # Safety
/// The builder and predicate must belong to this private fragment shader.
unsafe fn demote(shader: Scratch, alu: Alu<'_>, discard: Pred<'_>) {
    // SAFETY: Mesa's uses_discard is the first bit of the fragment arm.
    unsafe {
        pectin_ib_demote_if(alu, discard);
        (*shader.cast::<ShaderPrefix>()).fragment_flags |= 1;
    }
}

/// # Safety
/// Supply the private vertex shader after its base vertex pass.
pub(super) unsafe fn point(shader: Scratch) {
    // SAFETY: Both variables remain linked and the builder stays stationary
    // through the last store. No graph handles survive the metadata update.
    unsafe {
        let (Some(size), Some(position)) = (find(shader, POINT_SIZE), find(shader, POSITION))
        else {
            return;
        };
        let size = size.as_ptr();
        let position = position.as_ptr();
        let ty = variable_type(position);
        if !pectin_glsl_is_scalar(variable_type(size))
            || pectin_glsl_vector_elements(ty) != 4
            || pectin_glsl_bit_size(ty) != 32
        {
            return;
        }

        let mut builder = at_exit(shader);
        let alu = Alu::borrow(&mut builder);
        let value = load(alu, size);
        let bits = value.shape().1;
        let value = if bits == 32 {
            value
        } else {
            pectin_ib_f2f32(alu.nir, value).expect("point size widening")
        };
        let point = alu.point_size(value);
        let result = if bits == 32 {
            point.size
        } else {
            pectin_ib_f2fN(alu, point.size, bits.into()).expect("point size conversion")
        };
        pectin_ib_store_var(alu.nir, size, result, 1);
        let adjusted = alu.point_position(load(alu, position), point.hidden);
        pectin_ib_store_var(alu.nir, position, adjusted, 0xf);
        nir_progress(true, builder.implementation(), pectin_nir_control_flow);
    }
}

/// # Safety
/// Supply a private fragment shader. Step zero clears stencil and steps
/// one through eight select a writable bit.
pub(super) unsafe fn stencil(shader: Scratch, step: u32) {
    // SAFETY: The output list remains linked through all mode changes.
    // No variable or builder is reused during the subsequent cleanup.
    unsafe {
        let stencil = find(shader, STENCIL);
        if let Some(out) = stencil
            && step != 0
        {
            let mut builder = at_exit(shader);
            let alu = Alu::borrow(&mut builder);
            let discard = alu.stencil_discard(load(alu, out.as_ptr()), step);
            demote(shader, alu, discard);
        }

        for (output, location) in shader_outputs(shader) {
            let is_stencil = NonNull::new(output) == stencil;
            let action = stencil_output(step, is_stencil, location == SAMPLE_MASK);
            if matches!(action, Output::Keep) {
                continue;
            }
            make_temporary(output);
            if matches!(action, Output::ClearWritten) {
                (*shader.cast::<ShaderPrefix>()).outputs_written &= !(1 << location);
            }
        }
        let entry = pectin_sample_inline_shader_get_entrypoint(shader);
        nir_progress(true, entry, pectin_nir_control_flow);
        nir_fixup_deref_modes(shader);
        NirOptimization::LowerGlobals.run(shader);
        NirOptimization::LowerVariables.run(shader);
    }
}
