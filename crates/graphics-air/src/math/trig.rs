//! Higher-precision OpenCL operations, including trigonometric range reduction.
#![allow(
    clippy::excessive_precision,
    reason = "Preserve air_math.c's Chebyshev coefficients"
)]

use super::{float, polynomial, remainder, sign_of};
use crate::nir::{Builder, Def, LocalType, Pred};
use core::f64::consts::{FRAC_1_PI, FRAC_2_PI, FRAC_PI_2, PI};

fn any<'a>(b: Builder<'a>, value: Pred<'a>) -> Pred<'a> {
    let mut result = b.pred_channel(value, 0);
    for i in 1..value.components() {
        result = b.or(result, b.pred_channel(value, i));
    }
    result
}

// Payne and Hanek reduction for large arguments. For x = m 2^(e - 23),
// multiply only the bits of 2/pi starting at 2^(25 - e), skipping whole turns.
fn large_argument<'a>(b: Builder<'a>, x: Def<'a>) -> (Def<'a>, Def<'a>) {
    const TWO_OVER_PI: [u32; 8] = [
        0, 0xa2f9836e, 0x4e441529, 0xfc2757d1, 0xf534ddc0, 0xdb629599, 0x3c439041, 0xfe5163ab,
    ];
    let m = b.ior_imm(b.iand_imm(x, 0x7f_ffff), 0x80_0000);
    let bit = b.iadd_imm(b.iand_imm(b.ushr_imm(x, 23), 0xff), -127 - 25 + 32);
    let word = b.ushr_imm(bit, 5);
    let shift = b.iand_imm(bit, 31);
    let words = [0, 1, 2, 3].map(|i| {
        let mut w = b.imm_int(TWO_OVER_PI[i] as i32);
        for k in 1..5 {
            w = b.bcsel(
                b.ieq_imm(word, k as u64),
                b.imm_int(TWO_OVER_PI[i + k] as i32),
                w,
            );
        }
        w
    });
    let aligned = b.ieq_imm(shift, 0);
    let back = b.isub_imm(32, shift);
    let f = [0, 1, 2].map(|i| {
        b.bcsel(
            aligned,
            words[i],
            b.ior(b.ishl(words[i], shift), b.ushr(words[i + 1], back)),
        )
    });

    // Fraction of a turn as 64 bits.
    let mid = b.imul(m, f[1]);
    let lo = b.iadd(mid, b.umul_high(m, f[2]));
    let hi = b.iadd(b.imul(m, f[0]), b.umul_high(m, f[1]));
    let hi = b.iadd(hi, b.b2i32(b.ult(lo, mid)));
    let turn = b.ushr_imm(b.iadd_imm(hi, 0x2000_0000), 30);

    // Convert the magnitude of the remaining signed fraction of a quarter turn.
    let rh = b.ior(b.ishl_imm(hi, 2), b.ushr_imm(lo, 30));
    let rl = b.ishl_imm(lo, 2);
    let negative = b.ilt_imm(rh, 0);
    let rh = b.bcsel(
        negative,
        b.iadd(b.bit_not(rh), b.b2i32(b.ieq_imm(rl, 0))),
        rh,
    );
    let rl = b.bcsel(negative, b.ineg(rl), rl);
    let zeros = b.isub_imm(31, b.ufind_msb(b.ior_imm(rh, 1)));
    let top = b.bcsel(
        b.ieq_imm(zeros, 0),
        rh,
        b.ior(b.ishl(rh, zeros), b.ushr(rl, b.isub_imm(32, zeros))),
    );
    let scale = b.ishl_imm(b.isub_imm(127 - 32, zeros), 23);
    let left = b.fmul_imm(b.fmul(b.u2f32(top), scale), FRAC_PI_2);
    let left = b.bcsel(b.xor(negative, b.ilt_imm(x, 0)), b.fneg(left), left);
    let turn = b.bcsel(b.ilt_imm(x, 0), b.ineg(turn), turn);
    (left, turn)
}

// x = quadrant * pi / 2 + r, with r in [-pi / 4, pi / 4].
fn reduce_quadrant<'a>(b: Builder<'a>, x: Def<'a>) -> (Def<'a>, Def<'a>) {
    // Split pi/2 into 11-bit pieces for exact products with quadrants below 2^13.
    let q = b.fround_even(b.fmul_imm(x, FRAC_2_PI));
    let mut r = x;
    for part in [0x3fc9_0000, 0x39fd_a000, 0x33a2_2000, 0x2c34_611a] {
        r = b.fsub(r, b.fmul_imm(q, f64::from(f32::from_bits(part))));
    }
    let quadrant = b.f2i32(q);
    let n = x.components();
    let rv = b.local(LocalType::Float, n, c"r");
    let qv = b.local(LocalType::Int, n, c"quadrant");
    b.store(rv, r);
    b.store(qv, quadrant);
    let a = b.fabs(x);
    let large = b.iand(b.fge(a, b.imm_float(8192.0)), b.flt_imm(a, f32::INFINITY));
    b.if_then(any(b, large), || {
        let (left, turn) = large_argument(b, x);
        b.store(rv, b.bcsel(large, left, r));
        b.store(qv, b.bcsel(large, turn, quadrant));
    });
    let quadrant = b.load(qv);
    (b.load(rv), quadrant)
}

// Chebyshev interpolations below have relative errors at most 1.2e-9.
fn quadrant_function<'a>(b: Builder<'a>, which: u8, r: Def<'a>, quadrant: Def<'a>) -> Def<'a> {
    const SIN: &[f32] = &[-0.166666667, 0.00833333183, -0.00019840063, 2.72468691e-06];
    const COS: &[f32] = &[
        0.0416666667,
        -0.00138888876,
        2.48005782e-05,
        -2.72982115e-07,
    ];
    let z = b.fmul(r, r);
    let s = b.fadd(r, b.fmul(b.fmul(r, z), polynomial(b, z, SIN)));
    let h = b.fmul_imm(z, 0.5);
    let w = b.fsub_imm(1.0, h);
    let c = b.fadd(
        w,
        b.fadd(
            b.fsub(b.fsub_imm(1.0, w), h),
            b.fmul(b.fmul(z, z), polynomial(b, z, COS)),
        ),
    );
    let odd = b.ine_imm(b.iand_imm(quadrant, 1), 0);
    if which == b't' {
        return b.bcsel(odd, b.fneg(b.fdiv(c, s)), b.fdiv(s, c));
    }
    let v = if which == b's' {
        b.bcsel(odd, c, s)
    } else {
        b.bcsel(odd, s, c)
    };
    let turned = b.iand_imm(
        if which == b's' {
            quadrant
        } else {
            b.iadd_imm(quadrant, 1)
        },
        2,
    );
    b.bcsel(b.ine_imm(turned, 0), b.fneg(v), v)
}

fn quadrant_function_pi<'a>(b: Builder<'a>, which: u8, x: Def<'a>) -> Def<'a> {
    let x = b.fsub(x, b.fmul_imm(b.fround_even(b.fmul_imm(x, 0.5)), 2.0));
    let q = b.fround_even(b.fmul_imm(x, 2.0));
    let r = b.fmul_imm(b.fsub(x, b.fmul_imm(q, 0.5)), PI);
    let quadrant = b.f2i32(q);
    let v = quadrant_function(b, which, r, quadrant);
    if which != b't' {
        return v;
    }
    // tanpi(n + 1/2) is +inf for even n, -inf for odd n.
    let odd = b.ine_imm(b.iand_imm(quadrant, 1), 0);
    let pole = b.bcsel(
        b.ine_imm(b.iand_imm(quadrant, 2), 0),
        b.imm_float(f32::NEG_INFINITY),
        b.imm_float(f32::INFINITY),
    );
    b.bcsel(b.iand(odd, b.feq_imm(r, 0.0)), pole, v)
}

// Excess of the nearest single-precision value over pi.
const PI_EXCESS: f64 = 8.74227766e-08;

fn from_pi<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    b.fsub(b.imm_float(PI as f32), b.fadd_imm(x, PI_EXCESS))
}

fn from_half_pi<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    b.fsub(
        b.imm_float(FRAC_PI_2 as f32),
        b.fadd_imm(x, PI_EXCESS / 2.0),
    )
}

fn atan_core<'a>(b: Builder<'a>, t: Def<'a>) -> Def<'a> {
    const C: &[f32] = &[
        -0.333333333,
        0.199999903,
        -0.14285318,
        0.111047068,
        -0.0903674234,
        0.0741749695,
        -0.0576071605,
        0.0383274454,
        -0.0192610808,
        0.00620725429,
        -0.000936299422,
    ];
    let z = b.fmul(t, t);
    b.fadd(t, b.fmul(b.fmul(t, z), polynomial(b, z, C)))
}

fn atan2<'a>(b: Builder<'a>, y: Def<'a>, x: Def<'a>) -> Def<'a> {
    let ax = b.fabs(x);
    let ay = b.fabs(y);
    let big = b.fmax(ax, ay);
    let small = b.fmin(ax, ay);
    // Keep the reciprocal and the quotient out of the denormal range.
    const LARGE: f32 = f32::from_bits((127 + 100) << 23);
    const DOWN: f32 = f32::from_bits((127 - 60) << 23);
    const UP: f32 = f32::from_bits((127 + 60) << 23);
    let scale = b.bcsel(
        b.fge(big, b.imm_float(LARGE)),
        b.imm_float(DOWN),
        b.bcsel(b.flt_imm(big, DOWN), b.imm_float(UP), b.imm_float(1.0)),
    );
    let t = b.fdiv(b.fmul(small, scale), b.fmul(big, scale));
    let t = b.bcsel(b.feq_imm(big, 0.0), b.imm_float(0.0), t);
    let t = b.bcsel(
        b.feq_imm(big, f32::INFINITY),
        b.bcsel(
            b.feq_imm(small, f32::INFINITY),
            b.imm_float(1.0),
            b.imm_float(0.0),
        ),
        t,
    );
    let r = atan_core(b, t);
    let r = b.bcsel(b.flt(ax, ay), from_half_pi(b, r), r);
    let r = b.bcsel(b.ilt_imm(x, 0), from_pi(b, r), r);
    let r = sign_of(b, r, y);
    b.bcsel(b.or(b.fneu(x, x), b.fneu(y, y)), b.imm_float(f32::NAN), r)
}

fn atan<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    let a = b.fabs(x);
    let steep = b.flt(b.imm_float(1.0), a);
    let r = atan_core(b, b.bcsel(steep, b.frcp(a), a));
    let r = sign_of(b, b.bcsel(steep, from_half_pi(b, r), r), x);
    b.bcsel(b.fneu(x, x), x, r)
}

// Above 1/2, asin(a) = pi / 2 - 2 asin(sqrt((1 - a) / 2)).
fn asin<'a>(b: Builder<'a>, x: Def<'a>, cosine: bool) -> Def<'a> {
    const C: &[f32] = &[
        0.166666667,
        0.074999924,
        0.0446476638,
        0.0302691392,
        0.0236118139,
        0.0105744251,
        0.0309745289,
    ];
    let a = b.fabs(x);
    let upper = b.flt(b.imm_float(0.5), a);
    let z = b.bcsel(upper, b.fmul_imm(b.fsub_imm(1.0, a), 0.5), b.fmul(a, a));
    let s = b.bcsel(upper, b.fsqrt(z), a);
    let p = b.fadd(s, b.fmul(b.fmul(s, z), polynomial(b, z, C)));
    let twice = b.fmul_imm(p, 2.0);
    let r = if cosine {
        b.bcsel(
            upper,
            b.bcsel(b.flt_imm(x, 0.0), from_pi(b, twice), twice),
            from_half_pi(b, sign_of(b, p, x)),
        )
    } else {
        sign_of(b, b.bcsel(upper, from_half_pi(b, twice), p), x)
    };
    b.bcsel(b.fge(b.imm_float(1.0), a), r, b.imm_float(f32::NAN))
}

pub(super) fn precise_math<'a>(b: Builder<'a>, op: &[u8], args: &[Def<'a>]) -> Option<Def<'a>> {
    let x = args[0];
    if let [_, y] = *args {
        return Some(match op {
            b"atan2" => atan2(b, x, y),
            b"atan2pi" => b.fmul_imm(atan2(b, x, y), FRAC_1_PI),
            b"fmod" => remainder::fmod(b, x, y),
            b"remainder" => remainder::remainder(b, x, y).0,
            _ => return None,
        });
    }
    Some(match op {
        b"sin" | b"cos" | b"tan" => {
            let (r, q) = reduce_quadrant(b, x);
            quadrant_function(b, op[0], r, q)
        }
        b"sinpi" | b"cospi" | b"tanpi" => quadrant_function_pi(b, op[0], x),
        b"asin" | b"acos" => asin(b, x, op[1] == b'c'),
        b"asinpi" | b"acospi" => b.fmul_imm(asin(b, x, op[1] == b'c'), FRAC_1_PI),
        b"atan" => atan(b, x),
        b"atanpi" => b.fmul_imm(atan(b, x), FRAC_1_PI),
        b"atanh" => b.fmul_imm(
            float::log1p(b, b.fdiv(b.fmul_imm(x, 2.0), b.fsub_imm(1.0, x))),
            0.5,
        ),
        b"acosh" => b.bcsel(
            b.fge(x, b.imm_float(1.0)),
            float::acosh(b, x),
            b.imm_float(f32::NAN),
        ),
        b"sign" => b.bcsel(b.fneu(x, x), b.imm_float(0.0), b.fsign(x)),
        b"fract" => {
            let r = b.fmin(b.fsub(x, b.ffloor(x)), b.imm_float(1.0_f32.next_down()));
            let r = b.bcsel(b.feq_imm(b.fabs(x), f32::INFINITY), b.imm_float(0.0), r);
            b.bcsel(b.fneu(x, x), x, r)
        }
        _ => return None,
    })
}
