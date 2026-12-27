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

// SAFETY: air_math_abi.c appends a one-word store using these shader-owned
// definitions synchronously. A normal buffer store uses a wider write mask.
unsafe extern "C" {
    fn pectin_nir_atomic_store_ssbo<'a>(b: Builder<'a>, v: Def<'a>, slot: Def<'a>, off: Def<'a>);
}

impl<'a> Builder<'a> {
    pub(crate) fn atomic_store_ssbo(self, value: Def<'a>, slot: Def<'a>, offset: Def<'a>) {
        // SAFETY: All three definitions belong to the same live builder.
        unsafe { pectin_nir_atomic_store_ssbo(self, value, slot, offset) }
    }
}
