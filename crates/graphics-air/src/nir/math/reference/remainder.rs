//! Per-lane long division, with nearest-even correction for remquo.
use super::{Builder, Def, LocalType, MAX_COMPONENTS, control, signed};

fn divide<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> (Def<'a>, Def<'a>) {
    let rest = b.local(LocalType::Uint, 1, c"rest");
    let quotient = b.local(LocalType::Uint, 1, c"quotient");
    let bits = b.local(LocalType::Int, 1, c"bits");
    let ax = b.iand_imm(x, 0x7fff_ffff);
    let ay = b.iand_imm(y, 0x7fff_ffff);
    let exponent = b.ushr_imm(ay, 23);
    let significand = |v| b.ior_imm(b.iand_imm(v, 0x7f_ffff), 0x80_0000);
    let mx = significand(x);
    let my = significand(y);
    let less = b.ult(mx, my);
    let defined = b.iand(
        b.ult_imm(ax, 0x7f80_0000),
        b.iand(b.uge_imm(ay, 0x80_0000), b.uge(b.imm_int(0x7f80_0000), ay)),
    );
    let n = b.isub(b.ushr_imm(ax, 23), exponent);
    let smaller = b.ilt_imm(n, 0);
    b.store(rest, b.bcsel(less, mx, b.isub(mx, my)));
    b.store(quotient, b.b2i32(b.inot(b.or(less, smaller))));
    b.store(bits, b.bcsel(defined, n, b.imm_int(0)));
    control::repeat(
        b,
        || {
            let n = b.load(bits);
            (b.ige(b.imm_int(0), n), n)
        },
        |n| {
            let k = b.imin(n, b.imm_int(8));
            let t = b.ishl(b.load(rest), k);
            let digit = b.udiv(t, my);
            b.store(rest, b.isub(t, b.imul(digit, my)));
            b.store(quotient, b.ior(b.ishl(b.load(quotient), k), digit));
            b.store(bits, b.isub(n, k));
        },
    );
    let q = b.load(quotient);
    let r = b.fmul(
        b.fmul_imm(b.u2f32(b.load(rest)), 1.0 / 8388608.0),
        b.ishl_imm(exponent, 23),
    );
    (
        b.bcsel(defined, b.bcsel(smaller, ax, r), b.imm_float(f32::NAN)),
        q,
    )
}

pub(super) fn fmod<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
    let mut result = [x; MAX_COMPONENTS];
    let lanes = &mut result[..x.components() as usize];
    for (i, r) in lanes.iter_mut().enumerate() {
        *r = divide(b, b.channel(x, i as u32), b.channel(y, i as u32)).0;
    }
    let r = b.vector(lanes);
    b.bcsel(b.fneu(r, r), r, signed(b, r, x))
}

pub(in super::super) fn remainder<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    y: Def<'a>,
) -> (Def<'a>, Def<'a>) {
    let n = x.components() as usize;
    let mut result = [x; MAX_COMPONENTS];
    let quotient = b.precise(|| {
        let mut q = [x; MAX_COMPONENTS];
        for (i, (r, word)) in result[..n].iter_mut().zip(&mut q).enumerate() {
            let xi = b.channel(x, i as u32);
            let yi = b.channel(y, i as u32);
            let ay = b.fabs(yi);
            let (value, low) = divide(b, xi, yi);
            let rest = b.fsub(ay, value);
            let up = b.or(
                b.flt(rest, value),
                b.iand(b.feq(rest, value), b.ine_imm(b.iand_imm(low, 1), 0)),
            );
            let value = b.bcsel(up, b.fneg(rest), value);
            *r = b.bcsel(b.ilt_imm(xi, 0), b.fneg(value), value);
            let magnitude = b.iand_imm(b.iadd(low, b.b2i32(up)), 0x7fff_ffff);
            *word = b.bcsel(b.ilt_imm(b.ixor(xi, yi), 0), b.ineg(magnitude), magnitude);
        }
        b.vector(&q[..n])
    });
    (b.vector(&result[..n]), quotient)
}
