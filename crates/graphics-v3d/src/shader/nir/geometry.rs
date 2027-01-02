//! Layer routing from mfv3d_shader_abi.c at d1c6633d. Preserve the
//! original varying order and the provoking vertex of Metal strips.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{
    Nir, pectin_nir_elements, pectin_nir_gather, pectin_nir_locations, pectin_nir_lower_copies,
    pectin_nir_scalar, pectin_nir_separate, pectin_nir_ssa, pectin_nir_system, v3d_optimize_nir,
};
use crate::shader::builder::{Builder, glsl_array_type, glsl_type_builtin_uint};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::null_mut;

type Raw = *mut c_void;
const LAYER: i32 = 22;
const SLOTS: usize = 64;
const GEOMETRY: u32 = 3;

#[repr(C)]
struct Output {
    variable: Raw,
    ty: *const c_void,
    name: *const c_char,
    location: i32,
}

// Mesa 26.3.2 compiler/nir/nir.h. Only read an initialized definition's bit size.
#[repr(C, align(8))]
struct Definition {
    _state: [MaybeUninit<u8>; 21],
    bits: u8,
}

#[repr(C)]
struct Ops {
    deref: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    element: unsafe extern "C" fn(&mut Builder, Raw, i64) -> Raw,
    load: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    integer: unsafe extern "C" fn(&mut Builder, i32) -> Raw,
    u32: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    primitive_id: unsafe extern "C" fn(&mut Builder) -> Raw,
    and_imm: unsafe extern "C" fn(&mut Builder, Raw, u64) -> Raw,
    to_bool: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    select: unsafe extern "C" fn(&mut Builder, Raw, Raw, Raw) -> Raw,
    copy: unsafe extern "C" fn(&mut Builder, Raw, Raw),
    store: unsafe extern "C" fn(&mut Builder, Raw, Raw, u32),
    emit: unsafe extern "C" fn(&mut Builder),
    end: unsafe extern "C" fn(&mut Builder),
}

const _: () = {
    assert!(size_of::<Output>() == 32 && align_of::<Output>() == 8);
    assert!(offset_of!(Output, ty) == 8 && offset_of!(Output, name) == 16);
    assert!(offset_of!(Output, location) == 24);
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, bits) == 21);
    assert!(size_of::<Ops>() == 104 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, primitive_id) == 40 && offset_of!(Ops, copy) == 72);
    assert!(offset_of!(Ops, end) == 96);
};

// SAFETY: mfv3d_shader_abi.c checks the records and publishes immutable
// Mesa builder addresses. The shader retains every variable and definition.
unsafe extern "C" {
    safe static pectin_geometry_ops: Ops;
    fn pectin_nir_next_output(shader: Raw, previous: Raw) -> Output;
    fn pectin_nir_move_layer(variable: Raw, slot: u32);
    fn pectin_nir_copy_qualifiers(dst: Raw, src: Raw);
    fn pectin_nir_geometry_info(shader: Raw, vertices: u32, input: u32, output: u32);
}

/// # Safety
/// Supply this geometry shader's layer input and a valid vertex index.
unsafe fn layer_at(builder: &mut Builder, input: Raw, vertex: i64) -> Raw {
    let ops = &pectin_geometry_ops;
    // SAFETY: Each dereference is rooted in the same live input array.
    // The loaded scalar belongs to this shader through the final store.
    unsafe {
        let base = (ops.deref)(builder, input);
        let element = (ops.element)(builder, base, vertex);
        let value = (ops.load)(builder, element);
        if (*value.cast::<Definition>()).bits == 32 {
            value
        } else {
            (ops.u32)(builder, value)
        }
    }
}

impl Nir {
    fn output_variables(&self) -> impl Iterator<Item = Output> + '_ {
        let mut previous = null_mut();
        core::iter::from_fn(move || {
            // SAFETY: The borrowed shader owns this unchanged list. Start
            // at its head and resume only at the last returned variable.
            let output = unsafe { pectin_nir_next_output(self.raw(), previous) };
            previous = output.variable;
            (!previous.is_null()).then_some(output)
        })
    }

    fn relocate_layer(&mut self) -> Result<u32, &'static CStr> {
        let mut layer = null_mut();
        let mut used = 0u64;
        for output in self.output_variables() {
            if output.location == LAYER {
                layer = output.variable;
            } else if (0..64).contains(&output.location) {
                used |= 1u64 << output.location;
            }
        }
        if layer.is_null() {
            return Err(c"layered vertex stage: no layer output\n");
        }
        let Some(slot) = (32..=63).rev().find(|i| used & (1u64 << i) == 0) else {
            return Err(c"layered vertex stage: no free varying for the layer\n");
        };
        // SAFETY: The walk has ended. This exclusive shader still owns the
        // layer variable and the selected flat varying is free.
        unsafe {
            pectin_nir_move_layer(layer, slot);
            pectin_nir_gather(self.raw());
        }
        Ok(slot)
    }

    pub(in crate::shader) fn geometry(&mut self, prim: u8) -> Result<Self, &'static CStr> {
        let slot = self.relocate_layer()?;
        // MESA_PRIM_{POINTS,LINES,TRIANGLES} to point, line or triangle strip.
        let (vertices, input, output) = match prim {
            0 => (1, 0, 0),
            1 => (2, 1, 3),
            _ => (3, 4, 5),
        };
        let ops = &pectin_geometry_ops;
        // SAFETY: The vertex shader retains the GLSL types. The builder uses
        // the same static V3D options and creates a fresh geometry root.
        let mut builder = unsafe { Builder::for_stage(null_mut(), GEOMETRY, c"mf layer gs") };
        let gs = builder.shader();
        // SAFETY: Transfer the new root once. All builder operations precede drop.
        let owner =
            unsafe { Self::take(gs) }.ok_or(c"layered vertex stage: no geometry shader\n")?;
        // SAFETY: Only the new geometry shader receives geometry stage metadata.
        unsafe { pectin_nir_geometry_info(gs, vertices, input, output) };

        let mut pairs = [(null_mut(), null_mut()); SLOTS];
        let mut count = 0;
        let mut layer_input = null_mut();
        for source in self.output_variables() {
            if count == SLOTS {
                break;
            }
            // SAFETY: Mesa borrows the source's live type and optional name.
            // All created inputs and outputs belong to the new shader.
            unsafe {
                let ty = glsl_array_type(source.ty, vertices, 0);
                let input = builder.varying(true, ty, source.name);
                pectin_nir_copy_qualifiers(input, source.variable);
                if source.location == slot as i32 {
                    layer_input = input;
                    continue;
                }
                let output = builder.varying(false, source.ty, source.name);
                pectin_nir_copy_qualifiers(output, source.variable);
                pairs[count] = (input, output);
                count += 1;
            }
        }

        // SAFETY: Every element index is below the array size selected above.
        // Strip triangles have three inputs. Only a complete pair is copied.
        unsafe {
            let layer_output = builder.varying(
                false,
                (&raw const glsl_type_builtin_uint).cast(),
                c"layer".as_ptr(),
            );
            pectin_nir_move_layer(layer_output, LAYER as u32);
            let mut layer = if layer_input.is_null() {
                (ops.integer)(&mut builder, 0)
            } else {
                layer_at(&mut builder, layer_input, 0)
            };
            if !layer_input.is_null() && prim == 3 {
                // Odd strip triangles arrive as (i + 1, i, i + 2). Select
                // vertex i from input 1 on odd primitive IDs in each instance.
                let second = layer_at(&mut builder, layer_input, 1);
                let id = (ops.primitive_id)(&mut builder);
                let parity = (ops.and_imm)(&mut builder, id, 1);
                let odd = (ops.to_bool)(&mut builder, parity);
                layer = (ops.select)(&mut builder, odd, second, layer);
            }
            for vertex in 0..vertices {
                for &(input, output) in &pairs[..count] {
                    // Preserve Clang's destination-before-source instruction order.
                    let dst = (ops.deref)(&mut builder, output);
                    let array = (ops.deref)(&mut builder, input);
                    let src = (ops.element)(&mut builder, array, i64::from(vertex));
                    (ops.copy)(&mut builder, dst, src);
                }
                (ops.store)(&mut builder, layer_output, layer, 1);
                (ops.emit)(&mut builder);
            }
            (ops.end)(&mut builder);
        }

        // SAFETY: Construction is complete. No builder handle is used again.
        unsafe {
            pectin_nir_separate(gs);
            pectin_nir_lower_copies(gs);
            pectin_nir_elements(gs);
            pectin_nir_locations(gs);
            pectin_nir_ssa(gs);
            pectin_nir_system(gs);
            pectin_nir_scalar(gs);
            v3d_optimize_nir(null_mut(), gs);
            pectin_nir_gather(gs);
        }
        Ok(owner)
    }
}
