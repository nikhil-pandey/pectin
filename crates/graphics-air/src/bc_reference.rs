//! Independent reference from graphics/compiler/air_bc.c at ed9a47f7.
//! Keep the original Mesa emission order for the serialized shader comparison.
#![forbid(unsafe_code)]

use crate::nir::{Builder, Def};

fn endpoint<'a>(b: Builder<'a>, ends: Def<'a>, base: u32) -> Def<'a> {
    let component = |offset, bits, scale| {
        let field = b.ubitfield_extract_imm(ends, base + offset, bits);
        b.fmul_imm(b.u2f32(field), scale)
    };
    b.vec3(
        component(11, 5, 1.0 / 31.0),
        component(5, 6, 1.0 / 63.0),
        component(0, 5, 1.0 / 31.0),
    )
}

fn rgb<'a>(
    b: Builder<'a>,
    transparent_mode: bool,
    ends: Def<'a>,
    codes: Def<'a>,
    pixel: Def<'a>,
) -> Def<'a> {
    let shift = b.ishl_imm(pixel, 1);
    let code = b.iand_imm(b.ushr(codes, shift), 3);
    let start = endpoint(b, ends, 0);
    let end = endpoint(b, ends, 16);
    let odd = b.ieq_imm(b.iand_imm(code, 1), 1);
    let interpolated = b.uge_imm(code, 2);
    let thirds = b.bcsel(odd, b.imm_float(2.0 / 3.0), b.imm_float(1.0 / 3.0));
    let mut weight = b.bcsel(interpolated, thirds, b.b2f32(odd));
    let mut opacity = b.imm_float(1.0);
    let mut clear = b.imm_false();
    if transparent_mode {
        let last = b.ushr_imm(ends, 16);
        let first = b.iand_imm(ends, 65535);
        let short_palette = b.uge(last, first);
        let average = b.iand(short_palette, interpolated);
        weight = b.bcsel(average, b.imm_float(0.5), weight);
        clear = b.iand(short_palette, b.ieq_imm(code, 3));
        opacity = b.bcsel(clear, b.imm_float(0.0), opacity);
    }
    let mut value = b.flrp(start, end, b.replicate3(weight));
    if transparent_mode {
        value = b.bcsel(clear, b.imm_vec3(0.0, 0.0, 0.0), value);
    }
    let red = b.channel(value, 0);
    let green = b.channel(value, 1);
    let blue = b.channel(value, 2);
    b.vec4(red, green, blue, opacity)
}

fn component<'a>(
    b: Builder<'a>,
    signed: bool,
    low: Def<'a>,
    high: Def<'a>,
    pixel: Def<'a>,
) -> Def<'a> {
    let bit = b.iadd_imm(b.imul_imm(pixel, 3), 16);
    let lower = b.ushr(low, bit);
    let carry = b.ishl(high, b.isub_imm(32, bit));
    let joined = b.ior(lower, carry);
    let upper = b.uge_imm(bit, 32);
    let tail = b.ushr(high, b.iadd_imm(bit, -32));
    let code = b.iand_imm(b.bcsel(upper, tail, joined), 7);

    let read = |shift| {
        if signed {
            let raw = b.ibitfield_extract_imm(low, shift, 8);
            let scaled = b.fmul_imm(b.i2f32(raw), 1.0 / 127.0);
            (raw, b.fmax(scaled, b.imm_float(-1.0)))
        } else {
            let raw = b.ubitfield_extract_imm(low, shift, 8);
            (raw, b.fmul_imm(b.u2f32(raw), 1.0 / 255.0))
        }
    };
    let (a, start) = read(0);
    let (z, end) = read(8);
    let full = b.ilt(z, a);
    let unit = b.bcsel(full, b.imm_float(1.0 / 7.0), b.imm_float(1.0 / 5.0));
    let direct = b.ult_imm(code, 2);
    let index = b.u2f32(code);
    let slot = b.u2f32(b.iadd_imm(code, -1));
    let weight = b.bcsel(direct, index, b.fmul(slot, unit));
    let blend = b.flrp(start, end, weight);
    let minimum = b.ieq_imm(code, 6);
    let lo = b.imm_float(if signed { -1.0 } else { 0.0 });
    let bound = b.bcsel(minimum, lo, b.imm_float(1.0));
    let pinned = b.iand(b.inot(full), b.uge_imm(code, 6));
    b.bcsel(pinned, bound, blend)
}

pub(crate) fn reference<'a>(
    b: Builder<'a>,
    kind: u32,
    signed: bool,
    block: Def<'a>,
    x: Def<'a>,
    y: Def<'a>,
) -> Def<'a> {
    let zero = b.imm_float(0.0);
    let one = b.imm_float(1.0);
    let mut words = [zero; 4];
    let count = if matches!(kind, 1 | 4) { 2 } else { 4 };
    for (i, word) in words[..count].iter_mut().enumerate() {
        *word = b.channel(block, i as u32);
    }
    let pixel = b.ior(b.ishl_imm(y, 2), x);
    if kind == 1 {
        return rgb(b, true, words[0], words[1], pixel);
    }
    let first = if kind == 2 {
        let word = b.bcsel(b.uge_imm(pixel, 8), words[1], words[0]);
        let bit = b.ishl_imm(b.iand_imm(pixel, 7), 2);
        let nibble = b.iand_imm(b.ushr(word, bit), 15);
        b.fmul_imm(b.u2f32(nibble), 1.0 / 15.0)
    } else {
        component(b, signed, words[0], words[1], pixel)
    };
    match kind {
        4 => b.vec4(first, zero, zero, one),
        5 => {
            let second = component(b, signed, words[2], words[3], pixel);
            b.vec4(first, second, zero, one)
        }
        _ => {
            let color = rgb(b, false, words[2], words[3], pixel);
            b.insert_alpha(color, first)
        }
    }
}
