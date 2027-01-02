//! Mesa cleanup calls shared by V3D, compute and render shaders.
//! Mesa 26.3.2 src/compiler/nir/nir.h and nir_defines.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! src/compiler/glsl_types.h, Copyright © 2009 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

use super::{
    Raw, half, pectin_pass_nir_shader_get_entrypoint,
    traversal::{self, Instruction},
};
use core::ffi::{CStr, c_void};

#[derive(Clone, Copy)]
pub enum NirOptimization {
    LowerReturns,
    ConstantFolding,
    DeadControlFlow,
    RemovePhis,
    CopyPropagation,
    EliminateDeadCode,
    Algebraic,
    CommonSubexpressions,
    LowerGlobals,
    LowerVariables,
    RemoveDeadOutputs,
    RemoveDeadTemporaries,
    LowerVaryings,
    LowerInitializers,
    LowerOutputTemporaries,
    SplitCopies,
    LowerCopies,
    LowerSystemValues,
    LowerIoArrays,
    LowerIo,
    Scalarize,
    WidenHalf,
    LowerSharedTypes,
    LowerSharedIo,
    ZeroShared(u32),
    LowerComputeValues,
}

const INPUT: u32 = 1 << 2;
const OUTPUT: u32 = 1 << 3;
const SHARED: u32 = 1 << 24;
const OFFSET_32: u32 = 9;

// Mesa's six one-bit options start with frag_coord, front_face, point_coord.
#[repr(C)]
struct Varyings {
    flags: u8,
}

#[repr(C)]
struct ComputeValues {
    flags: u32,
    workgroups: [u32; 3],
}

const _: () = {
    assert!(size_of::<Varyings>() == 1 && align_of::<Varyings>() == 1);
    assert!(size_of::<ComputeValues>() == 16 && align_of::<ComputeValues>() == 4);
    assert!(core::mem::offset_of!(ComputeValues, workgroups) == 4);
};

// Use fragment and point coordinates as varyings. Compute has no hardware
// base workgroup ID and the dispatch grid is unknown at compile time.
const VARYINGS: Varyings = Varyings {
    flags: 1 | (1 << 2),
};
const COMPUTE_VALUES: ComputeValues = ComputeValues {
    flags: 0,
    workgroups: [0; 3],
};

type Filter = unsafe extern "C" fn(*const Instruction, *const c_void) -> bool;
type Layout = unsafe extern "C" fn(*const c_void, *mut u32, *mut u32);

// SAFETY: Mesa's nir.h declares each pass over a private nir_shader.
// The adapter checks the size and values of nir_variable_mode. A null
// options pointer selects normal variable elimination without a callback.
unsafe extern "C" {
    fn nir_lower_sysvals_to_varyings(shader: Raw, options: *const Varyings) -> bool;
    fn nir_lower_variable_initializers(shader: Raw, modes: u32) -> bool;
    fn nir_lower_io_vars_to_temporaries(shader: Raw, entry: Raw, modes: u32) -> bool;
    fn nir_split_var_copies(shader: Raw) -> bool;
    fn nir_lower_var_copies(shader: Raw) -> bool;
    fn nir_lower_system_values(shader: Raw) -> bool;
    fn nir_lower_io_array_vars_to_elements_no_indirects(shader: Raw, outputs_only: bool) -> bool;
    fn nir_lower_io(
        shader: Raw,
        modes: u32,
        size: unsafe extern "C" fn(*const c_void, bool) -> u32,
        options: u32,
    ) -> bool;
    fn glsl_count_vec4_slots(ty: *const c_void, vertex: bool, bindless: bool) -> u32;
    fn nir_lower_alu_to_scalar(shader: Raw, filter: Option<Filter>, data: *const c_void) -> bool;
    fn nir_lower_bit_size(
        shader: Raw,
        width: unsafe extern "C" fn(*const Instruction, Raw) -> u32,
        data: Raw,
    ) -> bool;
    fn nir_lower_vars_to_explicit_types(shader: Raw, modes: u32, layout: Layout) -> bool;
    fn glsl_get_natural_size_align_bytes(ty: *const c_void, size: *mut u32, align: *mut u32);
    fn nir_lower_explicit_io(shader: Raw, modes: u32, format: u32) -> bool;
    fn nir_zero_initialize_shared_memory(shader: Raw, size: u32, chunk: u32) -> bool;
    fn nir_lower_compute_system_values(shader: Raw, options: *const ComputeValues) -> bool;
    fn nir_lower_returns(shader: Raw) -> bool;
    fn nir_opt_constant_folding(shader: Raw) -> bool;
    fn nir_opt_dead_cf(shader: Raw) -> bool;
    fn nir_opt_remove_phis(shader: Raw) -> bool;
    fn nir_opt_copy_prop(shader: Raw) -> bool;
    fn nir_opt_dce(shader: Raw) -> bool;
    fn nir_opt_algebraic(shader: Raw) -> bool;
    fn nir_opt_cse(shader: Raw) -> bool;
    fn nir_lower_global_vars_to_local(shader: Raw) -> bool;
    fn nir_lower_vars_to_ssa(shader: Raw) -> bool;
    fn nir_remove_dead_variables(shader: Raw, modes: u32, options: *const c_void) -> bool;
}

/// # Safety
/// Mesa supplies an interned GLSL type during synchronous IO lowering.
unsafe extern "C" fn varying_slots(ty: *const c_void, _bindless: bool) -> u32 {
    // SAFETY: Match glsl_count_attribute_slots(type, false). V3D counts
    // all types as inter-stage varyings with bindless slots enabled.
    unsafe { glsl_count_vec4_slots(ty, false, true) }
}

impl NirOptimization {
    /// # Safety
    /// Own a private shader at a boundary suitable for the selected pass.
    /// Do not retain instructions or variable pointers across the call.
    pub unsafe fn run(self, shader: Raw) -> bool {
        // Match NIR_PASS stringification for NIR_SKIP and debug output.
        macro_rules! apply {
            ($pass:ident $(, $arg:expr)*) => {{
                const NAME: &CStr = match CStr::from_bytes_with_nul(
                    concat!(stringify!($pass), "\0").as_bytes(),
                ) {
                    Ok(name) => name,
                    Err(_) => panic!("invalid Mesa pass name"),
                };
                let when = concat!(
                    "after ", stringify!($pass), " in ", file!(), ":", line!(), "\0"
                );
                traversal::with_validation(shader, NAME, when.as_ptr().cast(), || {
                    $pass(shader $(, $arg)*)
                })
            }};
        }
        // SAFETY: Mesa operates synchronously on the retained shader
        // and all graph borrows end before the validation hooks.
        unsafe {
            match self {
                Self::LowerVaryings => apply!(nir_lower_sysvals_to_varyings, &VARYINGS),
                Self::LowerInitializers => apply!(nir_lower_variable_initializers, OUTPUT),
                Self::LowerOutputTemporaries => apply!(
                    nir_lower_io_vars_to_temporaries,
                    pectin_pass_nir_shader_get_entrypoint(shader),
                    OUTPUT
                ),
                Self::SplitCopies => apply!(nir_split_var_copies),
                Self::LowerCopies => apply!(nir_lower_var_copies),
                Self::LowerSystemValues => apply!(nir_lower_system_values),
                Self::LowerIoArrays => {
                    apply!(nir_lower_io_array_vars_to_elements_no_indirects, false)
                }
                Self::LowerIo => apply!(nir_lower_io, INPUT | OUTPUT, varying_slots, 0),
                Self::Scalarize => apply!(nir_lower_alu_to_scalar, None, core::ptr::null()),
                Self::WidenHalf => apply!(nir_lower_bit_size, half::width, core::ptr::null_mut()),
                Self::LowerSharedTypes => apply!(
                    nir_lower_vars_to_explicit_types,
                    SHARED,
                    glsl_get_natural_size_align_bytes
                ),
                Self::LowerSharedIo => apply!(nir_lower_explicit_io, SHARED, OFFSET_32),
                Self::ZeroShared(size) => apply!(nir_zero_initialize_shared_memory, size, 16),
                Self::LowerComputeValues => {
                    apply!(nir_lower_compute_system_values, &COMPUTE_VALUES)
                }
                Self::LowerReturns => apply!(nir_lower_returns),
                Self::ConstantFolding => apply!(nir_opt_constant_folding),
                Self::DeadControlFlow => apply!(nir_opt_dead_cf),
                Self::RemovePhis => apply!(nir_opt_remove_phis),
                Self::CopyPropagation => apply!(nir_opt_copy_prop),
                Self::EliminateDeadCode => apply!(nir_opt_dce),
                Self::Algebraic => apply!(nir_opt_algebraic),
                Self::CommonSubexpressions => apply!(nir_opt_cse),
                Self::LowerGlobals => apply!(nir_lower_global_vars_to_local),
                Self::LowerVariables => apply!(nir_lower_vars_to_ssa),
                Self::RemoveDeadOutputs => {
                    apply!(nir_remove_dead_variables, OUTPUT, core::ptr::null())
                }
                Self::RemoveDeadTemporaries => {
                    apply!(nir_remove_dead_variables, 1 << 23, core::ptr::null())
                }
            }
        }
    }
}
