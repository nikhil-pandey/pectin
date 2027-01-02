//! Shader-owned V3D atomic builders.
//! Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{Builder, Def};

// nir_atomic_op values checked against Mesa in air_math_abi.c.
#[repr(u32)]
pub(crate) enum Operation {
    Add = 0,
    SignedMin = 2,
    UnsignedMin = 3,
    SignedMax = 4,
    UnsignedMax = 5,
    And = 6,
    Or = 7,
    Xor = 8,
    Exchange = 9,
}

const COMPARE_EXCHANGE: u32 = 13;

indices!(Shared, 16, access: u32 => 4, base: i32 => 8, atomic_op: u32 => 12);
indices!(Global, 12, access: u32 => 4, atomic_op: u32 => 8);
indices!(Ssbo, 16, access: u32 => 4, atomic_op: u32 => 8, offset_shift: u32 => 12);

// SAFETY: air_math_abi.c verifies both sets of generated index records.
// Mesa copies all indices and returns a 32-bit definition for the old value.
unsafe extern "C" {
    safe static pectin_air_build_shared_atomic:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, Def<'a>, Def<'a>, Shared) -> Def<'a>;
    safe static pectin_air_build_global_atomic_2x32:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, Def<'a>, Def<'a>, Global) -> Def<'a>;
    safe static pectin_air_build_ssbo_atomic:
        for<'a> unsafe extern "C" fn(Builder<'a>, u32, Def<'a>, Def<'a>, Def<'a>, Ssbo) -> Def<'a>;
    safe static pectin_air_build_shared_atomic_swap: for<'a> unsafe extern "C" fn(
        Builder<'a>,
        u32,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        Shared,
    ) -> Def<'a>;
    safe static pectin_air_build_global_atomic_swap_2x32: for<'a> unsafe extern "C" fn(
        Builder<'a>,
        u32,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        Global,
    )
        -> Def<'a>;
    safe static pectin_air_build_ssbo_atomic_swap: for<'a> unsafe extern "C" fn(
        Builder<'a>,
        u32,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        Ssbo,
    ) -> Def<'a>;
}

impl<'a> Builder<'a> {
    pub(crate) fn atomic_shared(self, off: Def<'a>, value: Def<'a>, op: Operation) -> Def<'a> {
        let indices = Shared {
            atomic_op: op as u32,
            ..Shared::default()
        };
        // SAFETY: The offset and source are live in this shared-memory operation.
        let result = unsafe { pectin_air_build_shared_atomic(self, 32, off, value, indices) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn atomic_global(self, addr: Def<'a>, value: Def<'a>, op: Operation) -> Def<'a> {
        let indices = Global {
            atomic_op: op as u32,
            ..Global::default()
        };
        // SAFETY: The split address and source belong to this shader.
        let result = unsafe { pectin_air_build_global_atomic_2x32(self, 32, addr, value, indices) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn atomic_ssbo(
        self,
        slot: Def<'a>,
        off: Def<'a>,
        value: Def<'a>,
        op: Operation,
    ) -> Def<'a> {
        let indices = Ssbo {
            atomic_op: op as u32,
            ..Ssbo::default()
        };
        // SAFETY: The binding, offset and source belong to this shader.
        let result = unsafe { pectin_air_build_ssbo_atomic(self, 32, slot, off, value, indices) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn swap_shared(self, off: Def<'a>, expected: Def<'a>, desired: Def<'a>) -> Def<'a> {
        let indices = Shared {
            atomic_op: COMPARE_EXCHANGE,
            ..Shared::default()
        };
        // SAFETY: The address and comparison operands belong to this shader.
        let result = unsafe {
            pectin_air_build_shared_atomic_swap(self, 32, off, expected, desired, indices)
        };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn swap_global(self, addr: Def<'a>, expected: Def<'a>, desired: Def<'a>) -> Def<'a> {
        let indices = Global {
            atomic_op: COMPARE_EXCHANGE,
            ..Global::default()
        };
        // SAFETY: The split address and comparison operands belong to this shader.
        let result = unsafe {
            pectin_air_build_global_atomic_swap_2x32(self, 32, addr, expected, desired, indices)
        };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn swap_ssbo(
        self,
        slot: Def<'a>,
        off: Def<'a>,
        expected: Def<'a>,
        desired: Def<'a>,
    ) -> Def<'a> {
        let indices = Ssbo {
            atomic_op: COMPARE_EXCHANGE,
            ..Ssbo::default()
        };
        // SAFETY: The binding, offset and comparison operands belong to this shader.
        let result = unsafe {
            pectin_air_build_ssbo_atomic_swap(self, 32, slot, off, expected, desired, indices)
        };
        assert!(!result.0.is_null());
        result
    }
}
