//! Emit AIR arithmetic in the same order as the Clang-built air_math.c.
//! V3D flushes denormals and lacks a fused multiply-add.
#![forbid(unsafe_code)]

use crate::nir::{Builder, Def};

mod float;
mod integer;
mod remainder;
mod trig;

pub(crate) use float::gamma_sign;
pub(crate) use integer::{float_to_int, int_sat, round_half};
pub(crate) use remainder::remainder;

// Only a list of exactly three operands adds the third to a 24-bit product.
// The other arithmetic builders use at most the first three operands.
pub(crate) fn operand_count(op: &[u8], count: usize) -> usize {
    if count > 3 && matches!(op, b"mul24" | b"mad24") {
        2
    } else {
        count.min(3)
    }
}

pub(crate) fn math<'a>(
    b: Builder<'a>,
    op: &[u8],
    args: &[Def<'a>],
    signed: bool,
) -> Option<Def<'a>> {
    let bits = args.first()?.bits();
    match op {
        b"abs" | b"abs_diff" | b"add_sat" | b"sub_sat" | b"hadd" | b"rhadd" | b"mul_hi"
        | b"mad_hi" | b"mad_sat" | b"mul24" | b"mad24" => integer::math(b, op, args, signed),
        _ if bits > 32 || (bits != 32 && op == b"nextafter") => None,
        _ => floating(b, op, args, bits, float::math),
    }
}

pub(crate) fn precise_math<'a>(b: Builder<'a>, op: &[u8], args: &[Def<'a>]) -> Option<Def<'a>> {
    let bits = args.first()?.bits();
    if args.len() > 2 || !(16..=32).contains(&bits) {
        return None;
    }
    floating(b, op, args, bits, trig::precise_math)
}

fn floating<'a>(
    b: Builder<'a>,
    op: &[u8],
    args: &[Def<'a>],
    bits: u32,
    emit: impl FnOnce(Builder<'a>, &[u8], &[Def<'a>]) -> Option<Def<'a>>,
) -> Option<Def<'a>> {
    b.precise(|| {
        if bits == 32 {
            return emit(b, op, args);
        }
        // Widen the half arguments but leave e.g. pown's integer exponent alone.
        // Even a missed lookup can emit conversions in the original builder.
        let mut wide = [args[0]; 3];
        for (dest, &arg) in wide.iter_mut().zip(args) {
            *dest = if arg.bits() == bits {
                b.f2f32(arg)
            } else {
                arg
            };
        }
        emit(b, op, &wide[..args.len()]).map(|result| b.f2f16(result))
    })
}

pub(crate) fn sign_of<'a>(b: Builder<'a>, magnitude: Def<'a>, sign: Def<'a>) -> Def<'a> {
    b.ior(
        b.iand_imm(magnitude, 0x7fff_ffff),
        b.iand_imm(sign, 0x8000_0000),
    )
}

fn polynomial<'a>(b: Builder<'a>, x: Def<'a>, coefficients: &[f32]) -> Def<'a> {
    let (&leading, rest) = coefficients.split_last().unwrap();
    let mut p = b.imm_float(leading);
    for &coefficient in rest.iter().rev() {
        p = b.fadd_imm(b.fmul(p, x), f64::from(coefficient));
    }
    p
}
