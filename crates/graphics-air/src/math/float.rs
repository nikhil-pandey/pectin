//! Floating-point functions shared by Metal and OpenCL.

use super::{polynomial, sign_of};
use crate::nir::{Builder, Def, Pred};
use core::f32::consts::PI;
use core::f64::consts::{LN_2, LOG2_E};

fn ln<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    b.fmul_imm(b.flog2(x), LN_2)
}

fn exp<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    b.fexp2(b.fmul_imm(x, LOG2_E))
}

// The rounding error of 1 + x cancels in x / ((1 + x) - 1).
pub(super) fn log1p<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    let u = b.fadd_imm(x, 1.0);
    let d = b.fadd_imm(u, -1.0);
    let r = b.fmul(ln(b, u), b.fdiv(x, d));
    let r = b.bcsel(b.feq_imm(d, 0.0), x, r);
    b.bcsel(b.feq_imm(u, f32::INFINITY), u, r)
}

// Use the Taylor series below 0.5, where subtracting one loses precision.
fn expm1<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    const C: &[f32] = &[
        1.0,
        1.0 / 2.0,
        1.0 / 6.0,
        1.0 / 24.0,
        1.0 / 120.0,
        1.0 / 720.0,
        1.0 / 5040.0,
        1.0 / 40320.0,
    ];
    b.bcsel(
        b.flt_imm(b.fabs(x), 0.5),
        b.fmul(x, polynomial(b, x, C)),
        b.fadd_imm(exp(b, x), -1.0),
    )
}

fn hypot<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
    let x = b.fabs(x);
    let y = b.fabs(y);
    let big = b.fmax(x, y);
    let r = b.fdiv(b.fmin(x, y), big);
    let h = b.fmul(big, b.fsqrt(b.fadd_imm(b.fmul(r, r), 1.0)));
    let h = b.bcsel(b.or(b.fneu(x, x), b.fneu(y, y)), b.imm_float(f32::NAN), h);
    b.bcsel(
        b.or(b.feq_imm(big, 0.0), b.feq_imm(big, f32::INFINITY)),
        big,
        h,
    )
}

fn cbrt<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    let a = b.fabs(x);
    let y = b.fexp2(b.fmul_imm(b.flog2(a), 1.0 / 3.0));
    // One step of Newton's method.
    let y = b.fsub(y, b.fmul_imm(b.fsub(y, b.fdiv(a, b.fmul(y, y))), 1.0 / 3.0));
    let y = b.bcsel(b.or(b.feq_imm(a, 0.0), b.feq_imm(a, f32::INFINITY)), a, y);
    sign_of(b, y, x)
}

// Chebyshev interpolations of erf(x) / x in x² up to 1, then erfc(x) e^(x²) / t
// in t = 1 / (1 + x / 2). Relative errors are 1.3e-9 and 5.5e-11.
#[allow(
    clippy::excessive_precision,
    clippy::approx_constant,
    reason = "Keep air_math.c's published coefficients"
)]
fn erf<'a>(b: Builder<'a>, x: Def<'a>, complement: bool) -> Def<'a> {
    const NEAR: &[f32] = &[
        1.12837917,
        -0.376126267,
        0.112835947,
        -0.026854212,
        0.00518908742,
        -0.000801686429,
        7.87587506e-05,
    ];
    const FAR: &[f32] = &[
        0.282096103,
        0.282050154,
        0.247505452,
        0.170396578,
        0.117386743,
        -0.133910703,
        0.284355311,
        -0.655547971,
        0.658014229,
        -0.310511437,
        0.0581546906,
    ];
    let a = b.fmin(b.fabs(x), b.imm_float(10.5));
    let mut inner = b.fmul(x, polynomial(b, b.fmul(x, x), NEAR));
    let t = b.frcp(b.fadd_imm(b.fmul_imm(a, 0.5), 1.0));
    let tail = b.fmul(
        exp(b, b.fneg(b.fmul(a, a))),
        b.fmul(t, polynomial(b, t, FAR)),
    );
    let outer = if complement {
        inner = b.fsub_imm(1.0, inner);
        b.bcsel(b.flt_imm(x, 0.0), b.fsub_imm(2.0, tail), tail)
    } else {
        sign_of(b, b.fsub_imm(1.0, tail), x)
    };
    let r = b.bcsel(b.flt_imm(a, 1.0), inner, outer);
    b.bcsel(b.fneu(x, x), x, r)
}

// Return ln(gamma(z)) and its divisor. Shift x below 7 up by 7 for Stirling's
// series, using gamma(x) = gamma(x + 7) / (x (x + 1) ... (x + 6)).
fn stirling<'a>(b: Builder<'a>, x: Def<'a>) -> (Def<'a>, Def<'a>) {
    let small = b.flt_imm(x, 7.0);
    let mut product = x;
    for i in 1..7 {
        product = b.fmul(product, b.fadd_imm(x, f64::from(i)));
    }
    let divisor = b.bcsel(small, product, b.imm_float(1.0));
    let z = b.bcsel(small, b.fadd_imm(x, 7.0), x);
    const C: &[f32] = &[1.0 / 12.0, -1.0 / 360.0, 1.0 / 1260.0];
    let r = b.frcp(z);
    let s = b.fmul(r, polynomial(b, b.fmul(r, r), C));
    let result = b.fadd(
        b.fsub(b.fmul(b.fadd_imm(z, -0.5), ln(b, z)), z),
        b.fadd_imm(s, 0.918_938_533_204_672_8), // ln(2 pi) / 2
    );
    (result, divisor)
}

fn gamma<'a>(b: Builder<'a>, x: Def<'a>, logarithm: bool) -> Def<'a> {
    // gamma(x) gamma(1 - x) = pi / sin(pi x) below 1/2.
    let mirror = b.flt_imm(x, 0.5);
    let z = b.bcsel(mirror, b.fsub_imm(1.0, x), x);
    let (l, divisor) = stirling(b, z);
    let r = b.fsub(x, b.fmul_imm(b.fround_even(b.fmul_imm(x, 0.5)), 2.0));
    let s = b.fsin(b.fmul_imm(r, core::f64::consts::PI));
    let pole = b.iand(b.fge(b.imm_float(0.0), x), b.feq(x, b.ffloor(x)));
    let huge = b.feq_imm(b.fabs(x), f32::INFINITY);
    if logarithm {
        let l = b.fsub(l, ln(b, divisor));
        let l = b.bcsel(
            mirror,
            b.fsub(ln(b, b.fdiv(b.imm_float(PI), b.fabs(s))), l),
            l,
        );
        return b.bcsel(b.or(pole, huge), b.imm_float(f32::INFINITY), l);
    }
    let g = b.fdiv(exp(b, l), divisor);
    let g = b.bcsel(mirror, b.fdiv(b.imm_float(PI), b.fmul(s, g)), g);
    let g = b.bcsel(
        b.feq_imm(x, 0.0),
        b.frcp(x),
        b.bcsel(pole, b.imm_float(f32::NAN), g),
    );
    b.bcsel(b.feq_imm(x, f32::INFINITY), x, g)
}

pub(crate) fn gamma_sign<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    let f = b.fmul_imm(b.ffloor(x), 0.5);
    let odd = b.fneu(f, b.ffloor(f));
    b.bcsel(b.iand(b.flt_imm(x, 0.0), odd), b.imm_int(-1), b.imm_int(1))
}

fn signed_power<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, odd: Pred<'a>) -> Def<'a> {
    let p = b.fexp2(b.fmul(y, b.flog2(b.fabs(x))));
    b.bcsel(odd, sign_of(b, p, x), p)
}

fn pow<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
    let whole = b.feq(y, b.ffloor(y));
    let half = b.fmul_imm(y, 0.5);
    let odd = b.iand(whole, b.fneu(half, b.ffloor(half)));
    let p = signed_power(b, x, y, odd);
    let negative = b.iand(b.flt_imm(x, 0.0), b.fneu(x, b.imm_float(f32::NEG_INFINITY)));
    let p = b.bcsel(b.iand(negative, b.inot(whole)), b.imm_float(f32::NAN), p);
    b.bcsel(
        b.or(b.feq_imm(y, 0.0), b.feq_imm(x, 1.0)),
        b.imm_float(1.0),
        p,
    )
}

fn nextafter<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
    let zero = b.feq_imm(x, 0.0);
    let away = b.equal_pred(b.flt(x, y), b.flt(b.imm_float(0.0), x));
    let r = b.bcsel(away, b.iadd_imm(x, 1), b.iadd_imm(x, -1));
    let r = b.bcsel(zero, b.ior_imm(b.iand_imm(y, 0x8000_0000), 1), r);
    let r = b.bcsel(b.feq(x, y), y, r);
    b.bcsel(b.fneu(x, x), x, b.bcsel(b.fneu(y, y), y, r))
}

fn logb<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    let e = b.iand_imm(b.ushr_imm(x, 23), 0xff);
    let r = b.i2f32(b.iadd_imm(e, -127));
    let r = b.bcsel(b.ieq_imm(e, 0), b.imm_float(f32::NEG_INFINITY), r);
    b.bcsel(b.ieq_imm(e, 255), b.fmul(x, x), r)
}

pub(super) fn acosh<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    let t = b.fadd_imm(x, -1.0);
    let r = log1p(b, b.fadd(t, b.fsqrt(b.fmul(t, b.fadd_imm(t, 2.0)))));
    b.bcsel(b.fge(x, b.imm_float(1e18)), b.fadd_imm(ln(b, x), LN_2), r)
}

fn asinh<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    let m = b.fabs(x);
    let q = b.fmul(m, m);
    let r = log1p(
        b,
        b.fadd(m, b.fdiv(q, b.fadd_imm(b.fsqrt(b.fadd_imm(q, 1.0)), 1.0))),
    );
    sign_of(
        b,
        b.bcsel(b.fge(m, b.imm_float(1e18)), b.fadd_imm(ln(b, m), LN_2), r),
        x,
    )
}

pub(super) fn math<'a>(b: Builder<'a>, op: &[u8], args: &[Def<'a>]) -> Option<Def<'a>> {
    let x = args[0];
    if args.len() == 1 {
        return Some(match op {
            b"acosh" => acosh(b, x),
            b"asinh" => asinh(b, x),
            b"cbrt" => cbrt(b, x),
            b"erf" | b"erfc" => erf(b, x, op == b"erfc"),
            b"expm1" => expm1(b, x),
            b"log1p" => log1p(b, x),
            b"logb" => logb(b, x),
            b"lgamma" | b"tgamma" => gamma(b, x, op == b"lgamma"),
            _ => return None,
        });
    }
    let y = args[1];
    Some(match op {
        b"hypot" => hypot(b, x, y),
        b"mad" => b.fadd(b.fmul(x, y), *args.get(2)?),
        b"nextafter" => nextafter(b, x, y),
        b"pow" => pow(b, x, y),
        b"pown" | b"rootn" => {
            let n = b.i2f32(y);
            let odd = b.ine_imm(b.iand_imm(y, 1), 0);
            if op == b"pown" {
                return Some(b.bcsel(
                    b.ieq_imm(y, 0),
                    b.imm_float(1.0),
                    signed_power(b, x, n, odd),
                ));
            }
            let r = signed_power(b, x, b.frcp(n), odd);
            let none = b.or(b.ieq_imm(y, 0), b.iand(b.flt_imm(x, 0.0), b.inot(odd)));
            b.bcsel(none, b.imm_float(f32::NAN), r)
        }
        _ => return None,
    })
}
