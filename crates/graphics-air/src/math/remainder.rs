//! Long division of two significands, eight bits at a time.

use super::sign_of;
use crate::nir::{Builder, Def, LocalType, MAX_COMPONENTS};

// Return the unsigned remainder and low 32 bits of the quotient for one component.
fn modulo<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> (Def<'a>, Def<'a>) {
    let rest = b.local(LocalType::Uint, 1, c"rest");
    let quotient = b.local(LocalType::Uint, 1, c"quotient");
    let bits = b.local(LocalType::Int, 1, c"bits");
    let ax = b.iand_imm(x, 0x7fff_ffff);
    let ay = b.iand_imm(y, 0x7fff_ffff);
    let ey = b.ushr_imm(ay, 23);
    let mx = b.ior_imm(b.iand_imm(x, 0x7f_ffff), 0x80_0000);
    let my = b.ior_imm(b.iand_imm(y, 0x7f_ffff), 0x80_0000);
    let less = b.ult(mx, my);
    let defined = b.iand(
        b.ult_imm(ax, 0x7f80_0000),
        b.iand(b.uge_imm(ay, 0x80_0000), b.uge(b.imm_int(0x7f80_0000), ay)),
    );
    let n = b.isub(b.ushr_imm(ax, 23), ey);
    let smaller = b.ilt_imm(n, 0);
    b.store(rest, b.bcsel(less, mx, b.isub(mx, my)));
    b.store(quotient, b.b2i32(b.inot(b.or(less, smaller))));
    b.store(bits, b.bcsel(defined, n, b.imm_int(0)));
    b.loop_until(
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
        b.fmul_imm(b.u2f32(b.load(rest)), 1.0 / 8_388_608.0),
        b.ishl_imm(ey, 23),
    );
    (
        b.bcsel(defined, b.bcsel(smaller, ax, r), b.imm_float(f32::NAN)),
        q,
    )
}

pub(super) fn fmod<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
    let mut out = [x; MAX_COMPONENTS];
    let n = x.components();
    for i in 0..n {
        out[i as usize] = modulo(b, b.channel(x, i), b.channel(y, i)).0;
    }
    let r = b.vector(&out[..n as usize]);
    b.bcsel(b.fneu(r, r), r, sign_of(b, r, x))
}

pub(crate) fn remainder<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> (Def<'a>, Def<'a>) {
    let n = x.components();
    let mut out = [x; MAX_COMPONENTS];
    let mut quotients = [x; MAX_COMPONENTS];
    let quotient = b.precise(|| {
        for i in 0..n {
            let xi = b.channel(x, i);
            let yi = b.channel(y, i);
            let ay = b.fabs(yi);
            let (r, q) = modulo(b, xi, yi);
            // Use the nearer multiple, breaking ties toward the even one.
            let rest = b.fsub(ay, r);
            let up = b.or(
                b.flt(rest, r),
                b.iand(b.feq(rest, r), b.ine_imm(b.iand_imm(q, 1), 0)),
            );
            let r = b.bcsel(up, b.fneg(rest), r);
            out[i as usize] = b.bcsel(b.ilt_imm(xi, 0), b.fneg(r), r);
            let q = b.iand_imm(b.iadd(q, b.b2i32(up)), 0x7fff_ffff);
            quotients[i as usize] = b.bcsel(b.ilt_imm(b.ixor(xi, yi), 0), b.ineg(q), q);
        }
        b.vector(&quotients[..n as usize])
    });
    // The original builder restores the caller's FP controls before this vector.
    (b.vector(&out[..n as usize]), quotient)
}
