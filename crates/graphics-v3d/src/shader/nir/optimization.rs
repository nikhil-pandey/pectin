//! Mesa cleanup calls shared by V3D, compute and render shaders.
//! Mesa 26.3.2 src/compiler/nir/nir.h and nir_defines.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{Raw, traversal};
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
}

// SAFETY: Mesa's nir.h declares each pass over a private nir_shader.
// The adapter checks the size and values of nir_variable_mode. A null
// options pointer selects normal variable elimination without a callback.
unsafe extern "C" {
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
                    apply!(nir_remove_dead_variables, 1 << 3, core::ptr::null())
                }
                Self::RemoveDeadTemporaries => {
                    apply!(nir_remove_dead_variables, 1 << 23, core::ptr::null())
                }
            }
        }
    }
}
