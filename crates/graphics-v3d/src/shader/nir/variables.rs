//! Shader input prediction and output traversal from mfv3d_shader_abi.c at fb62514e.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_defines.h}, Copyright © 2014 Connor Abbott.
//! src/compiler/list.h, Copyright © 2008, 2010 Intel Corporation.
//! src/compiler/glsl_types.h, Copyright © 2009 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

use super::{Input, Nir, Raw};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};

const INPUT: u32 = 1 << 2;
const OUTPUT: u32 = 1 << 3;
// Mesa's first variable data word holds the 26-bit mode and six flags.
// Both LP64 targets put interpolation at bits 39–41, location_frac at
// 42–43 and compact at 44. Only touch bytes containing the selected fields.
const MODE: u32 = (1 << 26) - 1;
const INTERPOLATION: u16 = 7 << 7;
const FRACTION: u16 = 3 << 10;
const COMPACT: u16 = 1 << 12;

#[repr(C)]
struct Link {
    next: *mut Link,
    _previous: MaybeUninit<usize>,
}

#[repr(C)]
struct List {
    _gc: MaybeUninit<usize>,
    head: Link,
    tail: Link,
}

#[repr(C)]
struct Variable {
    node: Link,
    ty: *const c_void,
    name: *const c_char,
    storage: u32,
    qualifiers: u16,
    _attributes: [MaybeUninit<u8>; 30],
    location: i32,
    _index: MaybeUninit<u32>,
    driver: u32,
}

const _: () = {
    assert!(size_of::<Link>() == 16 && offset_of!(Link, next) == 0);
    assert!(offset_of!(List, head) == 8 && offset_of!(List, tail) == 24);
    assert!(offset_of!(Variable, node) == 0 && offset_of!(Variable, ty) == 16);
    assert!(offset_of!(Variable, name) == 24 && offset_of!(Variable, storage) == 32);
    assert!(offset_of!(Variable, qualifiers) == 36);
    assert!(offset_of!(Variable, location) == 68 && offset_of!(Variable, driver) == 76);
};

// SAFETY: Mesa glsl_types.h. The native file checks the variable list
// layout and supplies addresses for both static inline GLSL accessors.
unsafe extern "C" {
    fn glsl_count_vec4_slots(ty: *const c_void, vertex: bool, bindless: bool) -> u32;
    fn glsl_without_array(ty: *const c_void) -> *const c_void;
    safe static pectin_nir_is_struct: unsafe extern "C" fn(*const c_void) -> bool;
    safe static pectin_nir_elements_in_type: unsafe extern "C" fn(*const c_void) -> u32;
}

/// # Safety
/// Keep the shader and all links in its variable list live and stationary.
/// The current variable may change modes before the next iteration.
unsafe fn variables(shader: Raw, mode: u32) -> impl Iterator<Item = *mut Variable> {
    let list = shader.cast::<List>();
    // SAFETY: The shader owns these sentinels, including for an empty list.
    let (mut next, tail) = unsafe { ((*list).head.next, &raw mut (*list).tail) };
    core::iter::from_fn(move || {
        while next != tail {
            let current = next.cast::<Variable>();
            // SAFETY: Every non-sentinel link begins a live variable. Save
            // the next link before exposing the current item to a caller.
            unsafe {
                next = (*next).next;
                if variable_mode(current.cast()) & mode != 0 {
                    return Some(current);
                }
            }
        }
        None
    })
}

/// # Safety
/// Supply a live variable with an initialized storage class.
pub unsafe fn variable_mode(variable: Raw) -> u32 {
    // SAFETY: Exclude the packed flags in the same checked word.
    unsafe { (*variable.cast::<Variable>()).storage & MODE }
}

/// # Safety
/// Retain a live variable with an initialized location.
pub unsafe fn variable_location(variable: Raw) -> i32 {
    // SAFETY: The adapter checks the location's offset and width.
    unsafe { (*variable.cast::<Variable>()).location }
}

/// # Safety
/// Retain a live Mesa variable through the read. Its interned GLSL type
/// must remain valid until the final use of the returned address.
pub unsafe fn variable_type(variable: Raw) -> *const c_void {
    // SAFETY: Every variable prefix contains a type pointer.
    unsafe { (*variable.cast::<Variable>()).ty }
}

/// # Safety
/// Retain the live variable and its scalar or vector type during the query.
pub unsafe fn variable_width(variable: Raw) -> u32 {
    // SAFETY: The caller retains the variable's interned GLSL type.
    unsafe { pectin_nir_elements_in_type(variable_type(variable)) }
}

/// # Safety
/// Own a freshly allocated varying on a private shader. Its initialized
/// qualifier word remains exclusive through this update.
pub unsafe fn set_variable_smooth(variable: Raw) {
    // SAFETY: The adapter verifies INTERP_MODE_SMOOTH == 1.
    unsafe { set_variable_interpolation(variable, 1) };
}

/// # Safety
/// Own the live variable exclusively and select a valid Mesa interpolation.
pub(crate) unsafe fn set_variable_interpolation(variable: Raw, mode: u32) {
    let variable = variable.cast::<Variable>();
    let bits = ((mode as u16) << 7) & INTERPOLATION;
    // SAFETY: Preserve the component fraction and all other qualifiers.
    unsafe { (*variable).qualifiers = ((*variable).qualifiers & !INTERPOLATION) | bits };
}

/// # Safety
/// Own the variable exclusively in its private shader and select a
/// valid location for its stage.
pub unsafe fn set_variable_location(variable: Raw, location: i32) {
    // SAFETY: The native adapter checks this signed 32-bit location.
    unsafe { (*variable.cast::<Variable>()).location = location };
}

/// # Safety
/// Keep the shader and its list stable. An output may become temporary
/// while it remains linked, before resuming the walk.
pub unsafe fn shader_outputs(shader: Raw) -> impl Iterator<Item = (Raw, i32)> {
    // SAFETY: The iterator yields only linked outputs in declaration order.
    unsafe { variables(shader, OUTPUT).map(|var| (var.cast(), variable_location(var.cast()))) }
}

/// # Safety
/// Retain an output on a private shader. The caller fixes dereference
/// modes before the next optimization pass.
pub unsafe fn make_temporary(variable: Raw) {
    let variable = variable.cast::<Variable>();
    // SAFETY: Preserve pass flags and qualifiers in the same word.
    unsafe { (*variable).storage = ((*variable).storage & !MODE) | (1 << 22) };
}

/// # Safety
/// Own a private output and select a free varying slot in this shader.
pub(super) unsafe fn move_layer(variable: Raw, slot: u32) {
    // SAFETY: Keep the component and all other flags while selecting flat interpolation.
    unsafe {
        set_variable_location(variable, slot as i32);
        set_variable_interpolation(variable, 2);
    }
}

/// # Safety
/// Supply a newly created geometry variable and a retained vertex output.
pub(super) unsafe fn copy_qualifiers(dst: Raw, src: Raw) {
    let (dst, src) = (dst.cast::<Variable>(), src.cast::<Variable>());
    let mask = INTERPOLATION | FRACTION;
    // SAFETY: These variables belong to separate live shader graphs.
    unsafe {
        (*dst).location = (*src).location;
        (*dst).qualifiers = ((*dst).qualifiers & !mask) | ((*src).qualifiers & mask);
    }
}

pub(super) struct Output {
    pub(super) variable: Raw,
    pub(super) ty: *const c_void,
    pub(super) name: *const c_char,
    pub(super) location: i32,
}

impl Nir {
    pub(super) fn output_variables(&self) -> impl Iterator<Item = Output> + '_ {
        // SAFETY: The borrowed shader owns each output and its optional name.
        unsafe {
            shader_outputs(self.raw()).map(|(variable, location)| Output {
                variable,
                ty: variable_type(variable),
                name: (*variable.cast::<Variable>()).name,
                location,
            })
        }
    }

    pub(super) fn input_variables(&self) -> impl Iterator<Item = Input> + '_ {
        // SAFETY: The borrowed shader retains every variable and its GLSL
        // type throughout prediction. The original type determines the slot
        // count even for arrays of structures.
        unsafe {
            variables(self.raw(), INPUT).map(|var| {
                let ty = (*var).ty;
                let qualifiers = (*var).qualifiers;
                Input {
                    location: (*var).location,
                    driver: (*var).driver,
                    fraction: u32::from((qualifiers & FRACTION) >> 10),
                    length: glsl_count_vec4_slots(ty, false, false),
                    elements: if pectin_nir_is_struct(glsl_without_array(ty)) {
                        4
                    } else {
                        pectin_nir_elements_in_type(ty)
                    },
                    compact: qualifiers & COMPACT != 0,
                }
            })
        }
    }
}
