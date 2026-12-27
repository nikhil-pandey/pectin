//! air_lower.h exports and Mesa builders used only by the translator.

use super::{Builder, Def, Pred, math::pectin_nir_restore};
use crate::air2nir::{self, BitOp};
use core::ffi::{CStr, c_char, c_void};
use core::ptr::null_mut;

builders! {
    "pectin_nir_math_";
    bit_count(x: Def<'a>) -> Def;
    find_lsb(x: Def<'a>) -> Def;
    fsat(x: Def<'a>) -> Def;
    imm_true() -> Pred;
    ine(x: Def<'a>, y: Def<'a>) -> Pred;
    uclz(x: Def<'a>) -> Def;
    u2u64(x: Def<'a>) -> Def;
    unpack_64_2x32_split_x(x: Def<'a>) -> Def if x.bits() == 64;
    unpack_64_2x32_split_y(x: Def<'a>) -> Def if x.bits() == 64;
    pack_snorm_2x16(x: Def<'a>) -> Def if x.components() == 2;
    pack_unorm_2x16(x: Def<'a>) -> Def if x.components() == 2;
    pack_unorm_4x8(x: Def<'a>) -> Def if x.components() == 4;
    unpack_snorm_2x16(x: Def<'a>) -> Def;
    unpack_unorm_2x16(x: Def<'a>) -> Def;
    unpack_unorm_4x8(x: Def<'a>) -> Def;
    rgb10a2_unorm(x: Def<'a>) -> Def if x.components() == 4;
    rgb10a2_float(x: Def<'a>) -> Def if x.components() == 4;
    rgb10a2_pack(x: Def<'a>) -> Def if x.components() == 4;
    rgb10a2_unpack(x: Def<'a>) -> Def;
    rgb(x: Def<'a>) -> Def if x.components() >= 3;
    format_linear_to_srgb(x: Def<'a>) -> Def;
    format_srgb_to_linear(x: Def<'a>) -> Def;
}

// SAFETY: air_math_abi.c saves the builder's FP controls as a uint32_t.
unsafe extern "C" {
    fn pectin_nir_exact(b: Builder<'_>) -> u32;
}

impl Builder<'_> {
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

/// # Safety
/// Supply an exclusive builder and an integer operand from its shader.
// SAFETY: Sole definition of mf_air_shift_count in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_shift_count<'a>(b: Builder<'a>, n: Def<'a>) -> Def<'a> {
    air2nir::shift_count(b, n)
}

/// # Safety
/// Supply an exclusive builder and a live integer operand in its shader.
// SAFETY: Sole definition of mf_air_bit_op in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_bit_op<'a>(b: Builder<'a>, x: Def<'a>, kind: u32) -> Def<'a> {
    let op = match kind {
        1 => BitOp::Clz,
        2 => BitOp::Popcount,
        _ => BitOp::Ctz,
    };
    air2nir::bit_op(b, x, op)
}

/// # Safety
/// Supply an exclusive builder and a live half or float operand from its shader.
// SAFETY: Sole definition of mf_air_hyperbolic in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_hyperbolic<'a>(b: Builder<'a>, x: Def<'a>, which: c_char) -> Def<'a> {
    air2nir::hyperbolic(b, x, which.to_ne_bytes()[0])
}

/// # Safety
/// Supply an exclusive builder, a NUL-terminated AIR intrinsic name and
/// the corresponding pack or unpack operand from the builder's shader.
// SAFETY: Sole definition of mf_air_pack in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_pack<'a>(
    b: Builder<'a>,
    name: *const c_char,
    x: Def<'a>,
) -> *mut c_void {
    // SAFETY: The caller's NUL-terminated name remains readable during emission.
    let name = unsafe { CStr::from_ptr(name) }.to_bytes();
    air2nir::pack(b, name, x).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply an exclusive builder and matching half or float operands from its shader.
// SAFETY: Sole definition of mf_air_fcmp in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_fcmp<'a>(
    b: Builder<'a>,
    predicate: u32,
    x: Def<'a>,
    y: Def<'a>,
) -> *mut c_void {
    air2nir::fcmp(b, predicate, x, y).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply an exclusive builder and matching integer operands from its shader.
// SAFETY: Sole definition of mf_air_icmp in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_icmp<'a>(
    b: Builder<'a>,
    predicate: u32,
    x: Def<'a>,
    y: Def<'a>,
) -> *mut c_void {
    air2nir::icmp(b, predicate, x, y).map_or(null_mut(), |v| v.0)
}
