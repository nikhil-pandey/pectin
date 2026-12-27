//! Emit Mesa NIR for BC1 through BC5 texels. Preserve the original builder
//! order because the serialized instruction stream participates in cache keys.
#![forbid(unsafe_code)]

use crate::nir::{Builder, Def};

fn rgb565<'a>(b: Builder<'a>, word: Def<'a>, at: u32) -> Def<'a> {
    let [r, g, blue] = [(11, 5), (5, 6), (0, 5)].map(|(shift, bits)| {
        let component = b.ubitfield_extract_imm(word, at + shift, bits);
        b.fmul_imm(b.u2f32(component), 1.0 / f64::from((1 << bits) - 1))
    });
    b.vec3(r, g, blue)
}

fn color_block<'a>(
    b: Builder<'a>,
    bc1: bool,
    ends: Def<'a>,
    indices: Def<'a>,
    texel: Def<'a>,
) -> Def<'a> {
    let index = b.iand_imm(b.ushr(indices, b.ishl_imm(texel, 1)), 3);
    let c0 = rgb565(b, ends, 0);
    let c1 = rgb565(b, ends, 16);
    let second = b.ieq_imm(b.iand_imm(index, 1), 1);
    let between = b.uge_imm(index, 2);
    let mut t = b.bcsel(
        between,
        b.bcsel(second, b.imm_float(2.0 / 3.0), b.imm_float(1.0 / 3.0)),
        b.b2f32(second),
    );
    let mut alpha = b.imm_float(1.0);
    let mut black = b.imm_false();
    if bc1 {
        // In three-color mode the fourth entry is transparent black.
        let three = b.uge(b.ushr_imm(ends, 16), b.iand_imm(ends, 0xffff));
        t = b.bcsel(b.iand(three, between), b.imm_float(0.5), t);
        black = b.iand(three, b.ieq_imm(index, 3));
        alpha = b.bcsel(black, b.imm_float(0.0), alpha);
    }
    let mut color = b.flrp(c0, c1, b.replicate3(t));
    if bc1 {
        color = b.bcsel(black, b.imm_vec3(0.0, 0.0, 0.0), color);
    }
    b.vec4(
        b.channel(color, 0),
        b.channel(color, 1),
        b.channel(color, 2),
        alpha,
    )
}

fn channel_block<'a>(
    b: Builder<'a>,
    signed: bool,
    lo: Def<'a>,
    hi: Def<'a>,
    texel: Def<'a>,
) -> Def<'a> {
    // Three-bit indices start at bit 16 and can straddle the word boundary.
    let at = b.iadd_imm(b.imul_imm(texel, 3), 16);
    let low = b.ior(b.ushr(lo, at), b.ishl(hi, b.isub_imm(32, at)));
    let index = b.iand_imm(
        b.bcsel(b.uge_imm(at, 32), b.ushr(hi, b.iadd_imm(at, -32)), low),
        7,
    );
    let [(e0, v0), (e1, v1)] = [0, 8].map(|offset| {
        if signed {
            let e = b.ibitfield_extract_imm(lo, offset, 8);
            (
                e,
                b.fmax(b.fmul_imm(b.i2f32(e), 1.0 / 127.0), b.imm_float(-1.0)),
            )
        } else {
            let e = b.ubitfield_extract_imm(lo, offset, 8);
            (e, b.fmul_imm(b.u2f32(e), 1.0 / 255.0))
        }
    });
    let eight = b.ilt(e1, e0);
    let step = b.bcsel(eight, b.imm_float(1.0 / 7.0), b.imm_float(1.0 / 5.0));
    let t = b.bcsel(
        b.ult_imm(index, 2),
        b.u2f32(index),
        b.fmul(b.u2f32(b.iadd_imm(index, -1)), step),
    );
    let result = b.flrp(v0, v1, t);
    let end = b.bcsel(
        b.ieq_imm(index, 6),
        b.imm_float(if signed { -1.0 } else { 0.0 }),
        b.imm_float(1.0),
    );
    b.bcsel(b.iand(b.inot(eight), b.uge_imm(index, 6)), end, result)
}

pub(crate) fn texel<'a>(
    b: Builder<'a>,
    kind: u32,
    signed: bool,
    block: Def<'a>,
    x: Def<'a>,
    y: Def<'a>,
) -> Def<'a> {
    let zero = b.imm_float(0.0);
    let one = b.imm_float(1.0);
    let lo = b.channel(block, 0);
    let hi = b.channel(block, 1);
    let extra = if matches!(kind, 1 | 4) {
        None
    } else {
        Some((b.channel(block, 2), b.channel(block, 3)))
    };
    let texel = b.ior(b.ishl_imm(y, 2), x);
    let Some((third, fourth)) = extra else {
        return if kind == 1 {
            color_block(b, true, lo, hi, texel)
        } else {
            b.vec4(channel_block(b, signed, lo, hi, texel), zero, zero, one)
        };
    };
    let first = if kind == 2 {
        let word = b.bcsel(b.uge_imm(texel, 8), hi, lo);
        let at = b.ishl_imm(b.iand_imm(texel, 7), 2);
        b.fmul_imm(b.u2f32(b.iand_imm(b.ushr(word, at), 15)), 1.0 / 15.0)
    } else {
        channel_block(b, signed, lo, hi, texel)
    };
    if kind == 5 {
        return b.vec4(
            first,
            channel_block(b, signed, third, fourth, texel),
            zero,
            one,
        );
    }
    b.insert_alpha(color_block(b, false, third, fourth, texel), first)
}
