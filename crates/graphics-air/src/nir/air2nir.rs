//! Mesa builders used by the AIR translator.

use super::{
    Builder, Def, Pred,
    math::{int_width, pectin_nir_restore},
};
use core::ffi::c_void;

fn float_width(bits: u32) -> bool {
    matches!(bits, 16 | 32 | 64)
}

impl<'a> Def<'a> {
    pub(crate) fn as_ptr(self) -> *mut c_void {
        self.0
    }

    pub(crate) fn predicate(self) -> Pred<'a> {
        assert_eq!(self.bits(), 1);
        Pred(self.0, self.1)
    }
}

impl<'a> Pred<'a> {
    pub(crate) fn def(self) -> Def<'a> {
        Def(self.0, self.1)
    }
}

builders! {
    "pectin_nir_math_";
    imm_float_n(value: f64, bits: u32) -> Def if float_width(bits);
    imm_zero(width: u32, bits: u32) -> Def if matches!(width, 1..=5 | 8 | 16) && int_width(bits);
    b2f(x: Pred<'a>, bits: u32) -> Def if float_width(bits);
    f2f(x: Def<'a>, bits: u32) -> Def if x.float_width() && float_width(bits);
    f2i(x: Def<'a>, bits: u32) -> Def if x.float_width() && matches!(bits, 8 | 16 | 32 | 64);
    f2u(x: Def<'a>, bits: u32) -> Def if x.float_width() && matches!(bits, 8 | 16 | 32 | 64);
    i2f(x: Def<'a>, bits: u32) -> Def if float_width(bits);
    u2f(x: Def<'a>, bits: u32) -> Def if float_width(bits);
    atan(x: Def<'a>) -> Def if x.float_width();
    atan2(y: Def<'a>, x: Def<'a>) -> Def if x.float_width() && x.bits() == y.bits();
    ball(x: Pred<'a>) -> Pred;
    bany(x: Pred<'a>) -> Pred;
    bit_count(x: Def<'a>) -> Def;
    bitfield_reverse(x: Def<'a>) -> Def;
    ddx(x: Def<'a>) -> Def;
    ddy(x: Def<'a>) -> Def;
    fcos(x: Def<'a>) -> Def;
    fdot(x: Def<'a>, y: Def<'a>) -> Def if x.components() == y.components();
    ffract(x: Def<'a>) -> Def;
    find_lsb(x: Def<'a>) -> Def;
    fpow(x: Def<'a>, y: Def<'a>) -> Def;
    frsq(x: Def<'a>) -> Def;
    fsat(x: Def<'a>) -> Def;
    ftrunc(x: Def<'a>) -> Def;
    imm_true() -> Pred;
    ine(x: Def<'a>, y: Def<'a>) -> Pred;
    ldexp(x: Def<'a>, y: Def<'a>) -> Def;
    sge(x: Def<'a>, y: Def<'a>) -> Def;
    ubitfield_extract(x: Def<'a>, offset: Def<'a>, bits: Def<'a>) -> Def;
    uclz(x: Def<'a>) -> Def;
    u2u64(x: Def<'a>) -> Def;
    unpack_64_2x32_split_x(x: Def<'a>) -> Def if x.bits() == 64;
    unpack_64_2x32_split_y(x: Def<'a>) -> Def if x.bits() == 64;
    pack_snorm_2x16(x: Def<'a>) -> Def if x.components() == 2;
    pack_snorm_4x8(x: Def<'a>) -> Def if x.components() == 4;
    pack_unorm_2x16(x: Def<'a>) -> Def if x.components() == 2;
    pack_unorm_4x8(x: Def<'a>) -> Def if x.components() == 4;
    unpack_snorm_2x16(x: Def<'a>) -> Def;
    unpack_snorm_4x8(x: Def<'a>) -> Def;
    unpack_unorm_2x16(x: Def<'a>) -> Def;
    unpack_unorm_4x8(x: Def<'a>) -> Def;
    rgb10a2_unorm(x: Def<'a>) -> Def if x.components() == 4;
    rgb10a2_float(x: Def<'a>) -> Def if x.components() == 4;
    rgb10a2_pack(x: Def<'a>) -> Def if x.components() == 4;
    rgb10a2_unpack(x: Def<'a>) -> Def;
    rgb565_unorm(x: Def<'a>) -> Def if x.components() == 3;
    rgb565_pack(x: Def<'a>) -> Def if x.components() == 3;
    rgb(x: Def<'a>) -> Def if x.components() >= 3;
    format_linear_to_srgb(x: Def<'a>) -> Def;
    format_srgb_to_linear(x: Def<'a>) -> Def;
}

// SAFETY: air_entry_abi.c updates the two requested builder flags and
// air_math_abi.c saves the builder's FP controls as a uint32_t.
unsafe extern "C" {
    fn pectin_air_preserve(b: Builder<'_>, nan: bool, inf: bool);
    fn pectin_nir_exact(b: Builder<'_>) -> u32;
}

impl Builder<'_> {
    pub(crate) fn preserve(self, nan: bool, inf: bool) {
        // SAFETY: Only the current shader's live builder is updated.
        unsafe { pectin_air_preserve(self, nan, inf) };
    }

    pub(crate) fn exact<T>(self, emit: impl FnOnce() -> T) -> T {
        // SAFETY: This builder owns its FP controls. Comparisons set only
        // nir_fp_exact and inherit the enclosing NaN and infinity flags.
        let saved = unsafe { pectin_nir_exact(self) };
        let result = emit();
        // SAFETY: The same live builder receives the controls it returned.
        unsafe { pectin_nir_restore(self, saved) };
        result
    }
}
