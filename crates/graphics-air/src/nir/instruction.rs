//! Mesa builders for plain LLVM instructions.

use super::{Builder, Def, math::int_width};

pub(crate) fn vector_width(width: u32) -> bool {
    matches!(width, 1..=5 | 8 | 16)
}

impl<'a> Builder<'a> {
    pub(crate) fn undef(self, width: u32, bits: u32) -> Def<'a> {
        assert!(vector_width(width));
        self.input_undef(width, bits)
    }
}

// Specialized-away arguments preserve the original LLVM width. A later
// plain-value lookup diagnoses unsupported vector lengths.
inline! {
    input_undef => undef(width: u32, bits: u32) -> Def where assert!(int_width(bits));
    bitcast_vector(x: Def<'a>, bits: u32) -> Def where assert!(matches!(bits, 8 | 16 | 32 | 64) && x.bits() >= 8 &&
        (x.components() * x.bits()).is_multiple_of(bits) &&
        vector_width(x.components() * x.bits() / bits));
    vector_extract(v: Def<'a>, i: Def<'a>) -> Def where
        assert!(vector_width(v.components()) && i.components() == 1);
    vector_insert(v: Def<'a>, x: Def<'a>, i: Def<'a>) -> Def where
        assert!(vector_width(v.components()) && x.components() == 1 && i.components() == 1);
    vector_insert_imm(v: Def<'a>, x: Def<'a>, i: u32) -> Def where
        assert!(vector_width(v.components()) && x.components() == 1 && i < v.components());
}

alu! { nir_build_alu2,
    frem(x: Def<'a>, y: Def<'a>) -> Def;
    idiv(x: Def<'a>, y: Def<'a>) -> Def;
    irem(x: Def<'a>, y: Def<'a>) -> Def;
    ishr(x: Def<'a>, y: Def<'a>) -> Def;
    umod(x: Def<'a>, y: Def<'a>) -> Def;
}
