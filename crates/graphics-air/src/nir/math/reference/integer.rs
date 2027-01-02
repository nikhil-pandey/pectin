//! Clamps, half rounding and signed or unsigned products.
use super::{Builder, Def};

pub(in super::super) fn int_sat<'a>(
    b: Builder<'a>,
    mut x: Def<'a>,
    from: bool,
    to: bool,
    bits: u32,
) -> Def<'a> {
    let have = x.bits();
    if from && !to {
        x = b.imax(x, b.imm_int_n(0, have));
    }
    if bits < have || (bits == have && !from && to) {
        let top = (1_u64 << (bits - u32::from(to))) - 1;
        if from && to {
            x = b.imax(x, b.imm_int_n(!top, have));
        }
        let limit = b.imm_int_n(top, have);
        x = if from {
            b.imin(x, limit)
        } else {
            b.umin(x, limit)
        };
    }
    if from { b.i2i(x, bits) } else { b.u2u(x, bits) }
}

pub(in super::super) fn float_to_int<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    round: u8,
    to: bool,
    bits: u32,
) -> Def<'a> {
    let x = match round {
        b'e' => b.fround_even(x),
        b'p' => b.fceil(x),
        b'n' => b.ffloor(x),
        _ => x,
    };
    b.precise(|| {
        let top = (1_u128 << (bits - u32::from(to))) as f32;
        let most = if to {
            (1_u64 << (bits - 1)) - 1
        } else {
            u64::MAX >> (64 - bits)
        };
        let r = if bits == 64 {
            if to { b.f2i64(x) } else { b.f2u64(x) }
        } else if to {
            b.i2i(b.f2i32(x), bits)
        } else {
            b.u2u(b.f2u32(x), bits)
        };
        let r = b.bcsel(b.fge(x, b.imm_float(top)), b.imm_int_n(most, bits), r);
        let low = b.flt(x, b.imm_float(if to { -top } else { 0.0 }));
        let r = b.bcsel(
            low,
            b.imm_int_n(if to { 1 << (bits - 1) } else { 0 }, bits),
            r,
        );
        b.bcsel(b.fneu(x, x), b.imm_int_n(0, bits), r)
    })
}

pub(in super::super) fn round_half<'a>(b: Builder<'a>, x: Def<'a>, round: u8) -> Def<'a> {
    let h = b.f2f16(x);
    if round == b'e' {
        return h;
    }
    let back = b.f2f32(h);
    let up = b.flt(back, x);
    let down = b.flt(x, back);
    let negative = b.ilt_imm(x, 0);
    let wrong = match round {
        b'p' => up,
        b'n' => down,
        _ => b.select_pred(negative, up, down),
    };
    let less = match round {
        b'p' => Some(negative),
        b'n' => Some(b.inot(negative)),
        _ => None,
    };
    let mut next = b.iadd_imm(h, -1);
    if let Some(less) = less {
        next = b.bcsel(less, next, b.iadd_imm(h, 1));
    }
    let zero = b.ieq_imm(b.iand_imm(h, 0x7fff), 0);
    if round != b'z' {
        let tiny = b.imm_int_n(if round == b'p' { 1 } else { 0x8001 }, 16);
        next = b.bcsel(zero, tiny, next);
    }
    b.bcsel(wrong, next, h)
}

fn limit<'a>(b: Builder<'a>, x: Def<'a>, bits: u32) -> Def<'a> {
    b.ixor(
        b.ishr_imm(x, bits - 1),
        b.imm_int_n((1 << (bits - 1)) - 1, bits),
    )
}

fn high<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, sg: bool) -> Def<'a> {
    let bits = x.bits();
    if bits >= 32 {
        return if sg {
            b.imul_high(x, y)
        } else {
            b.umul_high(x, y)
        };
    }
    let product = if sg {
        b.imul(b.i2i32(x), b.i2i32(y))
    } else {
        b.imul(b.u2u32(x), b.u2u32(y))
    };
    b.u2u(b.ushr_imm(product, bits), bits)
}

fn mad_sat<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, z: Def<'a>, sg: bool) -> Def<'a> {
    let bits = x.bits();
    if bits < 32 {
        let wide = |n| if sg { b.i2i32(n) } else { b.u2u32(n) };
        let sum = b.iadd(b.imul(wide(x), wide(y)), wide(z));
        return int_sat(b, sum, sg, sg, bits);
    }
    let low = b.imul(x, y);
    let upper = high(b, x, y, sg);
    let sum = b.iadd(low, z);
    let carry = b.b2i(b.ult(sum, z), bits);
    let upper = b.iadd(upper, carry);
    if !sg {
        return b.bcsel(b.ieq_imm(upper, 0), sum, b.imm_int_n(u64::MAX, bits));
    }
    let upper = b.iadd(upper, b.ishr_imm(z, bits - 1));
    let fits = b.ieq(upper, b.ishr_imm(sum, bits - 1));
    b.bcsel(fits, sum, limit(b, upper, bits))
}

pub(super) fn emit<'a>(b: Builder<'a>, op: &[u8], a: &[Def<'a>], sg: bool) -> Option<Def<'a>> {
    let x = a[0];
    if a.len() == 1 {
        return (op == b"abs").then(|| if sg { b.iabs(x) } else { x });
    }
    let y = a[1];
    Some(match op {
        b"abs_diff" if sg => b.isub(b.imax(x, y), b.imin(x, y)),
        b"abs_diff" => b.isub(b.umax(x, y), b.umin(x, y)),
        b"add_sat" if !sg => b.iadd(b.umin(x, b.bit_not(y)), y),
        b"sub_sat" if !sg => b.isub(b.umax(x, y), y),
        b"add_sat" => {
            let r = b.iadd(x, y);
            let over = b.ilt_imm(b.bit_and(b.ixor(x, r), b.ixor(y, r)), 0);
            b.bcsel(over, limit(b, x, x.bits()), r)
        }
        b"sub_sat" => {
            let r = b.isub(x, y);
            let over = b.ilt_imm(b.bit_and(b.ixor(x, y), b.ixor(x, r)), 0);
            b.bcsel(over, limit(b, x, x.bits()), r)
        }
        b"hadd" | b"rhadd" => {
            let d = b.ixor(x, y);
            let d = if sg {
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
        b"mul_hi" => high(b, x, y, sg),
        b"mad_hi" => b.iadd(high(b, x, y, sg), a[2]),
        b"mad_sat" => mad_sat(b, x, y, a[2], sg),
        b"mul24" | b"mad24" => {
            let narrow = |v| {
                if sg {
                    b.ishr_imm(b.ishl_imm(v, 8), 8)
                } else {
                    b.iand_imm(v, 0xff_ffff)
                }
            };
            let product = b.imul(narrow(x), narrow(y));
            if a.len() == 3 {
                b.iadd(product, a[2])
            } else {
                product
            }
        }
        _ => return None,
    })
}
