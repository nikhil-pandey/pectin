//! Mesa scalar queries for argument-buffer resource slots and buffer probes.
//! Mesa 26.3.2 src/compiler/nir/nir.h, Copyright © 2014 Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::Def;
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Scalar<'a> {
    pub(super) def: Def<'a>,
    pub(super) component: u32,
}

const _: () = {
    assert!(size_of::<Scalar>() == 16 && align_of::<Scalar>() == 8);
    assert!(core::mem::offset_of!(Scalar, component) == 8);
};

pub(crate) enum Term<'a> {
    Constant(u32),
    Add(Scalar<'a>, Scalar<'a>),
}

// SAFETY: air_math_abi.c checks nir_scalar's layout and exports the
// inline function addresses and generated iadd opcode from the same headers.
unsafe extern "C" {
    fn nir_scalar_chase_movs<'a>(scalar: Scalar<'a>) -> Scalar<'a>;
    safe static pectin_air_op_iadd: u32;
    safe static pectin_air_inline_scalar_is_const: unsafe extern "C" fn(Scalar<'_>) -> bool;
    safe static pectin_air_inline_scalar_as_uint: unsafe extern "C" fn(Scalar<'_>) -> u64;
    safe static pectin_air_inline_scalar_is_alu: unsafe extern "C" fn(Scalar<'_>) -> bool;
    safe static pectin_air_inline_scalar_alu_op: unsafe extern "C" fn(Scalar<'_>) -> u32;
    safe static pectin_air_inline_scalar_chase_alu_src:
        for<'a> unsafe extern "C" fn(Scalar<'a>, u32) -> Scalar<'a>;
}

impl<'a> Scalar<'a> {
    pub(crate) fn first(def: Def<'a>) -> Self {
        Self { def, component: 0 }
    }

    pub(super) fn resolved(self) -> Self {
        // SAFETY: The initial channel and each chased swizzle belong to
        // this live shader. Mesa follows only bit-exact moves and vectors.
        unsafe { nir_scalar_chase_movs(self) }
    }

    pub(super) fn constant(self) -> Option<u64> {
        // SAFETY: Only a constant source supports reading a literal value.
        unsafe {
            pectin_air_inline_scalar_is_const(self).then(|| pectin_air_inline_scalar_as_uint(self))
        }
    }

    pub(crate) fn term(self) -> Option<Term<'a>> {
        let source = self.resolved();
        if let Some(value) = source.constant() {
            return Some(Term::Constant(value as u32));
        }
        // SAFETY: Check the instruction kind before reading the opcode.
        // Both source indices exist on an integer addition.
        unsafe {
            if !pectin_air_inline_scalar_is_alu(source)
                || pectin_air_inline_scalar_alu_op(source) != pectin_air_op_iadd
            {
                return None;
            }
            Some(Term::Add(
                pectin_air_inline_scalar_chase_alu_src(source, 0),
                pectin_air_inline_scalar_chase_alu_src(source, 1),
            ))
        }
    }
}
