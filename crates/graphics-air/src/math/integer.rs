//! Saturating conversions, directed half rounding and integer arithmetic.

use crate::nir::{Builder, Def};

fn maximum(signed: bool, bits: u32) -> u64 {
    // AIR also accepts i1. Shift the sign bit separately so no shift reaches 64.
    u64::MAX >> (64 - bits) >> u32::from(signed)
}

fn convert<'a>(b: Builder<'a>, x: Def<'a>, signed: bool, bits: u32) -> Def<'a> {
    if signed {
        b.i2i(x, bits)
    } else {
        b.u2u(x, bits)
    }
}

pub(crate) fn int_sat<'a>(
    b: Builder<'a>,
    mut x: Def<'a>,
    from_signed: bool,
    to_signed: bool,
    bits: u32,
) -> Def<'a> {
    let have = x.bits();
    if from_signed && !to_signed {
        x = b.imax(x, b.imm_int_n(0, have));
    }
    if bits < have || (bits == have && !from_signed && to_signed) {
        let top = maximum(to_signed, bits);
        if from_signed && to_signed {
            x = b.imax(x, b.imm_int_n(!top, have));
        }
        let limit = b.imm_int_n(top, have);
        x = if from_signed {
            b.imin(x, limit)
        } else {
            b.umin(x, limit)
        };
    }
    convert(b, x, from_signed, bits)
}

pub(crate) fn float_to_int<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    round: u8,
    signed: bool,
    bits: u32,
) -> Def<'a> {
    let x = match round {
        b'e' => b.fround_even(x),
        b'p' => b.fceil(x),
        b'n' => b.ffloor(x),
        _ => x,
    };
    b.precise(|| {
        // First value past the type, including 2^64 for unsigned long.
        let top = f32::from_bits((127 + bits - u32::from(signed)) << 23);
        let result = match (bits, signed) {
            (64, true) => b.f2i64(x),
            (64, false) => b.f2u64(x),
            (_, true) => b.i2i(b.f2i32(x), bits),
            (_, false) => b.u2u(b.f2u32(x), bits),
        };
        let result = b.bcsel(
            b.fge(x, b.imm_float(top)),
            b.imm_int_n(maximum(signed, bits), bits),
            result,
        );
        let low = if signed { 1 << (bits - 1) } else { 0 };
        let result = b.bcsel(
            b.flt(x, b.imm_float(if signed { -top } else { 0.0 })),
            b.imm_int_n(low, bits),
            result,
        );
        b.bcsel(b.fneu(x, x), b.imm_int_n(0, bits), result)
    })
}

pub(crate) fn round_half<'a>(b: Builder<'a>, x: Def<'a>, round: u8) -> Def<'a> {
    let half = b.f2f16(x);
    if round == b'e' {
        return half;
    }
    let back = b.f2f32(half);
    let up = b.flt(back, x);
    let down = b.flt(x, back);
    let negative = b.ilt_imm(x, 0);
    let wrong = match round {
        b'p' => up,
        b'n' => down,
        _ => b.select_pred(negative, up, down),
    };
    // The next half toward zero has one less in its bit representation.
    let less = match round {
        b'p' => Some(negative),
        b'n' => Some(b.inot(negative)),
        _ => None,
    };
    let mut next = b.iadd_imm(half, -1);
    if let Some(less) = less {
        next = b.bcsel(less, next, b.iadd_imm(half, 1));
    }
    let zero = b.ieq_imm(b.iand_imm(half, 0x7fff), 0);
    if round != b'z' {
        let across_zero = if round == b'p' { 1 } else { 0x8001 };
        next = b.bcsel(zero, b.imm_int_n(across_zero, 16), next);
    }
    b.bcsel(wrong, next, half)
}

fn signed_limit<'a>(b: Builder<'a>, x: Def<'a>, bits: u32) -> Def<'a> {
    b.ixor(
        b.ishr_imm(x, bits - 1),
        b.imm_int_n(maximum(true, bits), bits),
    )
}

fn add_sat<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, signed: bool) -> Def<'a> {
    if !signed {
        return b.iadd(b.umin(x, b.bit_not(y)), y);
    }
    let sum = b.iadd(x, y);
    let overflow = b.ilt_imm(b.bit_and(b.ixor(x, sum), b.ixor(y, sum)), 0);
    b.bcsel(overflow, signed_limit(b, x, x.bits()), sum)
}

fn sub_sat<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, signed: bool) -> Def<'a> {
    if !signed {
        return b.isub(b.umax(x, y), y);
    }
    let diff = b.isub(x, y);
    let overflow = b.ilt_imm(b.bit_and(b.ixor(x, y), b.ixor(x, diff)), 0);
    b.bcsel(overflow, signed_limit(b, x, x.bits()), diff)
}

fn widen<'a>(b: Builder<'a>, x: Def<'a>, signed: bool) -> Def<'a> {
    if signed { b.i2i32(x) } else { b.u2u32(x) }
}

fn mul_hi<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, signed: bool) -> Def<'a> {
    let bits = x.bits();
    if matches!(bits, 32 | 64) {
        return if signed {
            b.imul_high(x, y)
        } else {
            b.umul_high(x, y)
        };
    }
    let product = b.imul(widen(b, x, signed), widen(b, y, signed));
    b.u2u(b.ushr_imm(product, bits), bits)
}

fn mad_sat<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, z: Def<'a>, signed: bool) -> Def<'a> {
    let bits = x.bits();
    if bits < 32 {
        let product = b.imul(widen(b, x, signed), widen(b, y, signed));
        let sum = b.iadd(product, widen(b, z, signed));
        return int_sat(b, sum, signed, signed, bits);
    }
    let lo = b.imul(x, y);
    let hi = mul_hi(b, x, y, signed);
    let sum = b.iadd(lo, z);
    let carry = b.b2i(b.ult(sum, z), bits);
    let hi = b.iadd(hi, carry);
    if !signed {
        return b.bcsel(b.ieq_imm(hi, 0), sum, b.imm_int_n(u64::MAX, bits));
    }
    let hi = b.iadd(hi, b.ishr_imm(z, bits - 1));
    let fits = b.ieq(hi, b.ishr_imm(sum, bits - 1));
    b.bcsel(fits, sum, signed_limit(b, hi, bits))
}

pub(super) fn math<'a>(
    b: Builder<'a>,
    op: &[u8],
    args: &[Def<'a>],
    signed: bool,
) -> Option<Def<'a>> {
    let x = args[0];
    if args.len() == 1 {
        return (op == b"abs").then(|| if signed { b.iabs(x) } else { x });
    }
    let y = args[1];
    Some(match op {
        b"abs_diff" if signed => b.isub(b.imax(x, y), b.imin(x, y)),
        b"abs_diff" => b.isub(b.umax(x, y), b.umin(x, y)),
        b"add_sat" => add_sat(b, x, y, signed),
        b"sub_sat" => sub_sat(b, x, y, signed),
        b"hadd" | b"rhadd" => {
            let d = b.ixor(x, y);
            let d = if signed {
                b.ishr_imm(d, 1)
            } else {
                b.ushr_imm(d, 1)
            };
            if op == b"hadd" {
                b.iadd(b.bit_and(x, y), d)
            } else {
                b.isub(b.ior(x, y), d)
            }
        }
        b"mul_hi" => mul_hi(b, x, y, signed),
        b"mad_hi" => b.iadd(mul_hi(b, x, y, signed), *args.get(2)?),
        b"mad_sat" => mad_sat(b, x, y, *args.get(2)?, signed),
        b"mul24" | b"mad24" => {
            let [x, y] = [x, y].map(|a| {
                if signed {
                    b.ishr_imm(b.ishl_imm(a, 8), 8)
                } else {
                    b.iand_imm(a, 0xff_ffff)
                }
            });
            let product = b.imul(x, y);
            if args.len() == 3 {
                b.iadd(product, args[2])
            } else {
                product
            }
        }
        _ => return None,
    })
}
