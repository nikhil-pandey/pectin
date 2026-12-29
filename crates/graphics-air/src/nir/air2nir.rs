//! air_lower.h exports and Mesa builders used only by the translator.

use super::{
    Builder, Def, Pred,
    math::{int_width, pectin_nir_restore},
};
#[cfg(feature = "comparison")]
use crate::air2nir::{self, BitOp, intrinsic};
use core::ffi::c_void;
#[cfg(feature = "comparison")]
use core::{
    ffi::{CStr, c_char},
    ptr::null_mut,
    slice,
};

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

/// # Safety
/// Supply an exclusive builder, a live input in its shader and the corresponding
/// scalar kinds ('s', 'u', 'f') and destination bit size from emit_inst.
// SAFETY: Sole definition of mf_air_convert in air_lower.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_convert<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    from: c_char,
    to: c_char,
    bits: u32,
) -> Def<'a> {
    intrinsic::convert(b, x, from.to_ne_bytes()[0], to.to_ne_bytes()[0], bits)
}

/// # Safety
/// Supply an exclusive builder, a NUL-terminated normalized name and a readable
/// array holding the first min(count, 4) live operands from the same shader.
/// The operands and result shape must match the indicated AIR or LLVM intrinsic.
// SAFETY: Sole definition of mf_air_intrinsic in air_lower.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_intrinsic<'a>(
    b: Builder<'a>,
    name: *const c_char,
    args: *const Def<'a>,
    count: u32,
    bits: u32,
    width: u32,
    fpclass_mask: u32,
    compared_fast_root: bool,
    opencl: bool,
) -> *mut c_void {
    // SAFETY: Both borrows end before returning to the caller. Its
    // four-element array is live and aligned even for a zero-argument call.
    let name = unsafe { CStr::from_ptr(name) }.to_bytes();
    // SAFETY: The caller initializes exactly this many input slots.
    let args = unsafe { slice::from_raw_parts(args, count.min(4) as usize) };
    if !int_width(bits) || args.iter().any(|x| x.0.is_null()) {
        return null_mut();
    }
    let call = intrinsic::Call {
        bits,
        width,
        fpclass_mask,
        compared_fast_root,
        opencl,
    };
    intrinsic::emit(b, name, args, call).map_or(null_mut(), |v| v.0)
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

/// # Safety
/// Supply an exclusive builder and an integer operand from its shader.
// SAFETY: Sole definition of mf_air_shift_count in air_lower.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_shift_count<'a>(b: Builder<'a>, n: Def<'a>) -> Def<'a> {
    air2nir::shift_count(b, n)
}

/// # Safety
/// Supply an exclusive builder and a live integer operand in its shader.
// SAFETY: Sole definition of mf_air_bit_op in air_lower.h.
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_hyperbolic<'a>(b: Builder<'a>, x: Def<'a>, which: c_char) -> Def<'a> {
    air2nir::hyperbolic(b, x, which.to_ne_bytes()[0])
}

/// # Safety
/// Supply an exclusive builder, a NUL-terminated AIR intrinsic name and
/// the corresponding pack or unpack operand from the builder's shader.
// SAFETY: Sole definition of mf_air_pack in air_lower.h.
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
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
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_icmp<'a>(
    b: Builder<'a>,
    predicate: u32,
    x: Def<'a>,
    y: Def<'a>,
) -> *mut c_void {
    air2nir::icmp(b, predicate, x, y).map_or(null_mut(), |v| v.0)
}
