//! AIR math reference from graphics/compiler/air_math.c at 72311229.
//! Keep the expression order independent of crate::math, down to conversions
//! left by unsuccessful lookups. The two builders share Mesa's primitives.
#![forbid(unsafe_code)]
#![allow(
    clippy::excessive_precision,
    reason = "Keep the original polynomial coefficients"
)]

use super::{Builder, Def, Pred, control};
use crate::nir::{LocalType, MAX_COMPONENTS};

mod float;
mod integer;
mod remainder;
mod trig;

pub(super) use float::gamma_sign;
pub(super) use integer::{float_to_int, int_sat, round_half};
pub(super) use remainder::remainder;

fn signed<'a>(b: Builder<'a>, magnitude: Def<'a>, sign: Def<'a>) -> Def<'a> {
    let low = b.iand_imm(magnitude, 0x7fff_ffff);
    let high = b.iand_imm(sign, 0x8000_0000);
    b.ior(low, high)
}

fn polynomial<'a>(b: Builder<'a>, x: Def<'a>, c: &[f32]) -> Def<'a> {
    let last = c.len() - 1;
    let mut p = b.imm_float(c[last]);
    for i in (0..last).rev() {
        p = b.fadd_imm(b.fmul(p, x), c[i].into());
    }
    p
}

pub(super) fn emit<'a>(
    b: Builder<'a>,
    op: &[u8],
    a: &[Def<'a>],
    is_signed: bool,
    precise: bool,
) -> Option<Def<'a>> {
    let bits = a.first()?.bits();
    if precise {
        if a.len() > 2 || !(16..=32).contains(&bits) {
            return None;
        }
    } else if matches!(
        op,
        b"abs"
            | b"abs_diff"
            | b"add_sat"
            | b"sub_sat"
            | b"hadd"
            | b"rhadd"
            | b"mul_hi"
            | b"mad_hi"
            | b"mad_sat"
            | b"mul24"
            | b"mad24"
    ) {
        return integer::emit(b, op, a, is_signed);
    } else if bits > 32 {
        return None;
    }
    b.precise(|| {
        let emit = |args: &[Def<'a>]| {
            if precise {
                trig::emit(b, op, args)
            } else {
                float::emit(b, op, args)
            }
        };
        if bits == 32 {
            return emit(a);
        }
        if op == b"nextafter" {
            return None;
        }
        let mut wide = [a[0]; 3];
        for (i, &arg) in a.iter().enumerate() {
            wide[i] = if arg.bits() == bits {
                b.f2f32(arg)
            } else {
                arg
            };
        }
        emit(&wide[..a.len()]).map(|r| b.f2f16(r))
    })
}
