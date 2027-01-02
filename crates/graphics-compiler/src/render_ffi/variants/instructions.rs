//! Vertex and fragment intrinsics on one private render clone. Point
//! coordinates use the original load, so their rewrite starts after it.

#[cfg(native_attribute_test)]
mod reference;
#[cfg(native_attribute_test)]
pub(super) use reference::expected;

use super::Scratch;
use crate::nir_ffi::{self, Kind};
use crate::render::xr;
use crate::sampling_nir::{
    Alu, Def,
    imageblock::{glsl_type_builtin_uint, pectin_ib_store_var},
    instruction,
    lower::Inputs,
};
use core::ffi::c_void;
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler::{
    set_variable_location, variable_location, variable_mode, variable_type,
};

// Checked against Mesa in native/compiler_abi.c.
const SHADER_IN: u32 = 4;
const SHADER_OUT: u32 = 8;
const POINT_COORD: i32 = 25;
const COLOR_ZERO: i32 = 4;
const FLOAT: u8 = 2;

type Variable = NonNull<c_void>;

// SAFETY: Mesa 26.3.2 nir.h rewrites only uses following the new definition.
// Keeping the point-coordinate load linked preserves its original consumers.
unsafe extern "C" {
    fn nir_def_rewrite_uses_after_instr(value: Def<'_>, new: Def<'_>, after: Scratch);
}

/// # Safety
/// Lend a private live shader and a valid fragment result location. Retain
/// the returned output through the last store emitted by this traversal.
unsafe fn word_output(b: Alu<'_>, location: i32) -> Option<Variable> {
    // SAFETY: The shader owns its variables. The name and GLSL singleton
    // have static lifetime. A failed allocation has no location to update.
    unsafe {
        let variable = nir_ffi::nir_variable_create(
            b.shader_ptr(),
            SHADER_OUT,
            (&raw const glsl_type_builtin_uint).cast(),
            c"xr_word".as_ptr(),
        );
        let output = NonNull::new(variable)?;
        set_variable_location(variable, location);
        Some(output)
    }
}

#[derive(Default)]
struct Xr {
    packed: Option<Variable>,
    mask: u32,
    invalid: bool,
}

/// # Safety
/// Lend the linked intrinsic, its builder and this traversal's state.
/// Any retained tile output belongs to the same private fragment shader.
unsafe fn visit(alu: Alu<'_>, instr: Scratch, kind: Kind, state: &mut Xr) -> bool {
    // SAFETY: The pass visits only intrinsics. Test the operation before
    // projecting its sources or indices, then finish emission before
    // removing the instruction. Each visit starts with a fresh cursor.
    unsafe {
        let input = Inputs::new(instr);
        match (kind, input.name()) {
            (Kind::Base, b"load_base_vertex") => {
                alu.before(instr);
                instruction::remove(instr, Some(alu.base_vertex()));
            }
            (Kind::Point, b"load_deref") => {
                let var = input.variable();
                if var.is_null()
                    || variable_mode(var) != SHADER_IN
                    || variable_location(var) != POINT_COORD
                {
                    return false;
                }
                let coord = input.result();
                if coord.shape().0 != 2 {
                    return false;
                }
                alu.after(instr);
                let value = alu.point_coord(coord);
                nir_def_rewrite_uses_after_instr(coord, value, value.instruction());
            }
            (Kind::Xr, b"load_tlb_color_brcm") => {
                if input.unsigned(0) != Some(0) {
                    return false;
                }
                let component = input.component();
                alu.before(instr);
                instruction::remove(instr, Some(alu.xr_load(component)));
            }
            (Kind::Xr, b"store_deref") => {
                let var = input.variable();
                if var.is_null()
                    || variable_mode(var) != SHADER_OUT
                    || variable_location(var) != COLOR_ZERO
                {
                    return false;
                }
                let rgba = input.value(1);
                let (components, bits) = rgba.shape();
                if !xr::valid_store(
                    nir_ffi::glsl_base_type(variable_type(var)) == FLOAT,
                    components,
                    bits,
                    input.write_mask(),
                ) {
                    state.invalid = true;
                    return false;
                }
                // The packed BGR10_XR tile stores one unsigned word per
                // pixel. Create that output only for the first valid store.
                alu.before(instr);
                let output = *state
                    .packed
                    .get_or_insert_with(|| word_output(alu, COLOR_ZERO).expect("XR output"));
                pectin_ib_store_var(alu.nir, output.as_ptr(), alu.xr_store(rgba, state.mask), 1);
                instruction::remove(instr, None);
            }
            _ => return false,
        }
    }
    true
}

/// # Safety
/// Retain exclusive access to the selected render clone during all edits.
/// Supply the first color attachment's write mask for XR stores.
pub(super) unsafe fn run(shader: Scratch, kind: Kind, mask: u32) -> Result<bool, ()> {
    // SAFETY: Forward exclusive access to this graph for the full traversal.
    let (invalid, packed) = unsafe { lower(shader, kind, mask) };
    if invalid { Err(()) } else { Ok(packed) }
}

/// # Safety
/// Uphold run's private shader contract. The attribute comparison checks
/// both flags independently, even for an invalid store.
pub(super) unsafe fn lower(shader: Scratch, kind: Kind, mask: u32) -> (bool, bool) {
    assert!(matches!(kind, Kind::Base | Kind::Point | Kind::Xr));
    let mut state = Xr {
        mask,
        ..Xr::default()
    };
    // SAFETY: Each intrinsic belongs to this private graph. The pass owns
    // any generated output across all functions of the shader.
    unsafe {
        nir_ffi::Pass::intrinsics(shader).run(|alu, instr| visit(alu, instr, kind, &mut state))
    };
    (state.invalid, state.packed.is_some())
}
