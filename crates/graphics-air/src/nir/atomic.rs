//! Shader-owned V3D atomic builders.

use super::{Builder, Def, c_void};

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

builders! {
    "pectin_nir_math_";
    atomic_shared(off: Def<'a>, value: Def<'a>, op: Operation) -> Def;
    atomic_global(addr: Def<'a>, value: Def<'a>, op: Operation) -> Def;
    atomic_ssbo(slot: Def<'a>, off: Def<'a>, value: Def<'a>, op: Operation) -> Def;
    swap_shared(off: Def<'a>, expected: Def<'a>, desired: Def<'a>) -> Def;
    swap_global(addr: Def<'a>, expected: Def<'a>, desired: Def<'a>) -> Def;
    swap_ssbo(slot: Def<'a>, off: Def<'a>, expected: Def<'a>, desired: Def<'a>) -> Def;
}
