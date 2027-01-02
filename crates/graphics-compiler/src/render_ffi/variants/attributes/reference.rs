//! Original point-size and stencil lowering from attributes_reference.inc
//! at 1666b124, adapted from graphics/compiler/mfcs.c at 9ae9698.
//! Use only the Mesa variable, builder and pass primitives.

use super::{
    Alu, NirOptimization, Scratch, ShaderPrefix, at_exit, demote, find, load, make_temporary,
    nir_fixup_deref_modes, nir_progress, pectin_glsl_bit_size, pectin_glsl_is_scalar,
    pectin_glsl_vector_elements, pectin_ib_f2f32, pectin_ib_f2fN, pectin_ib_store_var,
    pectin_nir_control_flow, pectin_sample_inline_shader_get_entrypoint, shader_outputs,
    variable_type,
};
use core::ptr::NonNull;

/// # Safety
/// Supply the original vertex shader with no other outstanding builders.
pub(in crate::render_ffi::variants) unsafe fn point(shader: Scratch) {
    // SAFETY: The shader retains both output variables. All SSA definitions
    // belong to its builder until the final position store.
    unsafe {
        let (Some(size), Some(position)) = (find(shader, 12), find(shader, 0)) else {
            return;
        };
        let size = size.as_ptr();
        let position = position.as_ptr();
        if !pectin_glsl_is_scalar(variable_type(size))
            || pectin_glsl_vector_elements(variable_type(position)) != 4
            || pectin_glsl_bit_size(variable_type(position)) != 32
        {
            return;
        }
        let mut builder = at_exit(shader);
        let b = Alu::borrow(&mut builder);
        let mut value = load(b, size);
        let bits = value.shape().1;
        if bits != 32 {
            value = pectin_ib_f2f32(b.nir, value).unwrap();
        }
        // Apple clamps NaN and +infinity to 511. V3D's one-pixel minimum
        // requires moving a sub-sixteenth point outside the clip volume.
        let nan = b.fneu(value, value);
        let max = b.imm_float(511.);
        let clamped = b.fmin(value, b.imm_float(511.));
        let value = b.bcsel(nan, max, clamped);
        let hidden = b.flt(value, b.imm_float(1. / 16.));
        let stored = if bits == 32 {
            value
        } else {
            pectin_ib_f2fN(b, value, bits.into()).unwrap()
        };
        pectin_ib_store_var(b.nir, size, stored, 1);
        let p = load(b, position);
        let result = b.bcsel(hidden, b.imm_vec4(-4., -4., 0.5, 1.), p);
        pectin_ib_store_var(b.nir, position, result, 0xf);
        nir_progress(true, builder.implementation(), pectin_nir_control_flow);
    }
}

/// # Safety
/// Supply the original fragment shader and a step from zero through eight.
pub(in crate::render_ffi::variants) unsafe fn stencil(shader: Scratch, step: u32) {
    // SAFETY: The variable list is stationary during mode changes. Cleanup
    // happens only after this pass has finished reading the last variable.
    unsafe {
        let stencil = find(shader, 1);
        if let Some(out) = stencil
            && step != 0
        {
            let mut builder = at_exit(shader);
            let b = Alu::borrow(&mut builder);
            let value = load(b, out.as_ptr());
            let mask = b.iand_imm(value, 1 << (step - 1));
            demote(shader, b, b.ieq_imm(mask, 0));
        }
        for (output, location) in shader_outputs(shader) {
            if NonNull::new(output) != stencil && step == 0 {
                continue;
            }
            make_temporary(output);
            // The sample mask keeps its outputs_written bit.
            if location != 3 {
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
