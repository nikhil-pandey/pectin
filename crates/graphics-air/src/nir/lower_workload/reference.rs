//! Arithmetic builders from graphics/compiler/air2nir.c at ca71b5d.
//! Keep the original instruction order and the explicit per-predicate cases.
#![forbid(unsafe_code)]

use super::Count;
use crate::nir::{Builder, Def, Pred};
use core::f64::consts::LOG2_E;

fn copy_sign<'a>(b: Builder<'a>, mag: Def<'a>, sign: Def<'a>) -> Def<'a> {
    b.ior(b.iand_imm(mag, 0x7fffffff), b.iand_imm(sign, 0x80000000))
}

pub(super) fn shift_count<'a>(b: Builder<'a>, n: Def<'a>) -> Def<'a> {
    // NIR takes 32-bit counts. V3D widens the 8- and 16-bit forms itself.
    if n.bits() == 64 { b.u2u32(n) } else { n }
}

// Near zero the exponential difference cancels, so use the Cephes tanhf
// polynomial for tanh and the Taylor series for sinh.
pub(super) fn hyperbolic<'a>(b: Builder<'a>, v: Def<'a>, which: u8) -> Def<'a> {
    let x = if v.bits() == 16 { b.f2f32(v) } else { v };
    let ax = b.fabs(x);
    let z = b.fmul(x, x);
    let d = if which == b't' {
        let e = b.fexp2(b.fmul_imm(ax, 2.0 * LOG2_E));
        let big = b.fsub_imm(1.0, b.fdiv(b.imm_float_n(2.0, 32), b.fadd_imm(e, 1.0)));
        let big = copy_sign(
            b,
            b.bcsel(b.fge(ax, b.imm_float(10.0)), b.imm_float_n(1.0, 32), big),
            x,
        );
        let mut p = b.fadd_imm(b.fmul_imm(z, -5.70498872745e-3), 2.06390887954e-2);
        p = b.fadd_imm(b.fmul(p, z), -5.37397155531e-2);
        p = b.fadd_imm(b.fmul(p, z), 1.33314422036e-1);
        p = b.fadd_imm(b.fmul(p, z), -3.33332819422e-1);
        b.bcsel(
            b.flt(ax, b.imm_float(0.625)),
            b.fadd(b.fmul(b.fmul(p, z), x), x),
            big,
        )
    } else {
        let k = b.fmul_imm(ax, LOG2_E);
        let ep = b.fexp2(b.fadd_imm(k, -1.0));
        let en = b.fexp2(b.fsub_imm(-1.0, k));
        if which == b'c' {
            b.fadd(ep, en)
        } else {
            let p = b.fadd_imm(b.fmul_imm(z, 1.0 / 5040.0), 1.0 / 120.0);
            let p = b.fadd_imm(b.fmul(p, z), 1.0 / 6.0);
            b.bcsel(
                b.flt(ax, b.imm_float(1.0)),
                b.fadd(b.fmul(b.fmul(p, z), x), x),
                copy_sign(b, b.fsub(ep, en), x),
            )
        }
    };
    if v.bits() == 16 { b.f2f16(d) } else { d }
}

pub(super) fn count<'a>(b: Builder<'a>, x: Def<'a>, kind: Count) -> Def<'a> {
    let w = x.bits();
    if w == 64 {
        let lo = b.unpack_64_2x32_split_x(x);
        let hi = b.unpack_64_2x32_split_y(x);
        let result = match kind {
            Count::Popcount => b.iadd(b.bit_count(lo), b.bit_count(hi)),
            Count::Clz => b.bcsel(b.ieq_imm(hi, 0), b.iadd_imm(b.uclz(lo), 32), b.uclz(hi)),
            Count::Ctz => b.bcsel(
                b.ieq_imm(lo, 0),
                b.bcsel(
                    b.ieq_imm(hi, 0),
                    b.imm_int(64),
                    b.iadd_imm(b.find_lsb(hi), 32),
                ),
                b.find_lsb(lo),
            ),
        };
        return b.u2u64(result);
    }
    let u = if w < 32 { b.u2u32(x) } else { x };
    let result = match kind {
        Count::Popcount => b.bit_count(u),
        Count::Clz if w < 32 => b.isub(b.uclz(u), b.imm_int((32 - w) as i32)),
        Count::Clz => b.uclz(u),
        Count::Ctz => b.bcsel(b.ieq_imm(u, 0), b.imm_int(w as i32), b.find_lsb(u)),
    };
    if w < 32 { b.u2u(result, w) } else { result }
}

pub(super) fn pack<'a>(b: Builder<'a>, name: &str, v: Def<'a>) -> Option<Def<'a>> {
    let pack = name.starts_with("air.pack.");
    let name = &name[if pack { 9 } else { 11 }..];
    let v = if !pack {
        b.u2u32(v)
    } else if v.bits() == 16 {
        b.f2f32(v)
    } else {
        v
    };
    if !pack && name.starts_with("unorm.rgb565.") {
        return Some(b.vec3(
            b.fmul_imm(b.u2f32(b.ubitfield_extract_imm(v, 0, 5)), 1.0 / 31.0),
            b.fmul_imm(b.u2f32(b.ubitfield_extract_imm(v, 5, 6)), 1.0 / 63.0),
            b.fmul_imm(b.u2f32(b.ubitfield_extract_imm(v, 11, 5)), 1.0 / 31.0),
        ));
    }
    if name.starts_with("snorm2x16.") {
        return Some(if pack {
            b.pack_snorm_2x16(v)
        } else {
            b.unpack_snorm_2x16(v)
        });
    }
    if name.starts_with("unorm2x16.") {
        return Some(if pack {
            b.pack_unorm_2x16(v)
        } else {
            b.unpack_unorm_2x16(v)
        });
    }
    if name.starts_with("unorm.rgb10a2.") {
        return Some(if pack {
            b.rgb10a2_pack(b.rgb10a2_unorm(v))
        } else {
            b.rgb10a2_float(b.rgb10a2_unpack(v))
        });
    }
    if name.starts_with("unorm4x8.srgb.") {
        let f = if pack {
            b.fsat(v)
        } else {
            b.unpack_unorm_4x8(v)
        };
        let rgb = b.rgb(f);
        let rgb = if pack {
            b.format_linear_to_srgb(rgb)
        } else {
            b.format_srgb_to_linear(rgb)
        };
        let f = b.vec4(
            b.channel(rgb, 0),
            b.channel(rgb, 1),
            b.channel(rgb, 2),
            b.channel(f, 3),
        );
        return Some(if pack { b.pack_unorm_4x8(f) } else { f });
    }
    None
}

fn unordered<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> Pred<'a> {
    let (mag, first) = if x.bits() == 16 {
        (0x7fff, 0x7c01)
    } else {
        (0x7fffffff, 0x7f800001)
    };
    b.or(
        b.uge_imm(b.iand_imm(x, mag), first),
        b.uge_imm(b.iand_imm(y, mag), first),
    )
}

// LLVM-C predicate numbers are checked by air2nir_passes.cpp.
pub(super) fn fcmp<'a>(b: Builder<'a>, p: u32, x: Def<'a>, y: Def<'a>) -> Option<Pred<'a>> {
    b.exact(|| {
        Some(match p {
            1 => b.feq(x, y),
            9 | 6 => {
                let r = b.or(b.feq(x, y), unordered(b, x, y));
                if p == 6 { b.inot(r) } else { r }
            }
            14 => b.fneu(x, y),
            4 => b.flt(x, y),
            12 => b.inot(b.fge(x, y)),
            2 => b.flt(y, x),
            10 => b.inot(b.fge(y, x)),
            5 => b.fge(y, x),
            13 => b.inot(b.flt(y, x)),
            3 => b.fge(x, y),
            11 => b.inot(b.flt(x, y)),
            7 => b.inot(unordered(b, x, y)),
            8 => unordered(b, x, y),
            15 => b.imm_true(),
            0 => b.imm_false(),
            _ => return None,
        })
    })
}

pub(super) fn icmp<'a>(b: Builder<'a>, p: u32, x: Def<'a>, y: Def<'a>) -> Option<Pred<'a>> {
    Some(match p {
        32 => b.ieq(x, y),
        33 => b.ine(x, y),
        40 => b.ilt(x, y),
        38 => b.ilt(y, x),
        41 => b.ige(y, x),
        39 => b.ige(x, y),
        36 => b.ult(x, y),
        34 => b.ult(y, x),
        37 => b.uge(y, x),
        35 => b.uge(x, y),
        _ => return None,
    })
}

// Numeric conversions at 0ba96e3, including Metal's one-bit boolean cases.
pub(super) fn convert<'a>(b: Builder<'a>, x: Def<'a>, from: u8, to: u8, bits: u32) -> Def<'a> {
    if bits == 1 && x.bits() == 1 {
        return x;
    }
    if bits == 1 {
        return if from == b'f' {
            b.fneu(x, b.imm_float_n(0.0, x.bits())).def()
        } else {
            b.ine(x, b.imm_int_n(0, x.bits())).def()
        };
    }
    if x.bits() == 1 {
        return if to == b'f' {
            b.b2f(x.predicate(), bits)
        } else {
            b.b2i(x.predicate(), bits)
        };
    }
    if from == b'f' {
        return match to {
            b'f' => b.f2f(x, bits),
            b's' => b.f2i(x, bits),
            _ => b.f2u(x, bits),
        };
    }
    if to == b'f' {
        return if from == b's' {
            b.i2f(x, bits)
        } else {
            b.u2f(x, bits)
        };
    }
    if from == b's' {
        b.i2i(x, bits)
    } else {
        b.u2u(x, bits)
    }
}
