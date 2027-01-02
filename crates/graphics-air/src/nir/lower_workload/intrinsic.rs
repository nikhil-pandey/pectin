//! Original AIR and LLVM prefix dispatch at 0ba96e3. The same arithmetic
//! library served the reference and the translator in the native fixture.
#![forbid(unsafe_code)]

use super::{Count, Intrinsic, reference};
use crate::math;
use crate::nir::{Builder, Def};
use core::f64::consts::{LN_2, LOG2_10, LOG2_E, LOG10_2, PI};

fn conversion<'a>(b: Builder<'a>, x: Def<'a>, name: &str, bits: u32) -> Option<Def<'a>> {
    let dst = name.as_bytes()[12];
    let src = name[14..].split_once('.')?.1.as_bytes().first().copied()?;
    if !b"fsu".contains(&dst) || !b"fsu".contains(&src) {
        return None;
    }
    let round = name
        .split_once(".rt")
        .and_then(|(_, rest)| rest.as_bytes().first())
        .copied();
    let sat = name.contains(".sat");
    if dst != b'f' && src != b'f' && sat {
        return Some(math::int_sat(b, x, src == b's', dst == b's', bits));
    }
    if dst != b'f' && src == b'f' && x.bits() == 32 && (round.is_some_and(|c| c != b'z') || sat) {
        return Some(math::float_to_int(
            b,
            x,
            round.unwrap_or(b'z'),
            dst == b's',
            bits,
        ));
    }
    Some(reference::convert(b, x, src, dst, bits))
}

fn derivative<'a>(b: Builder<'a>, v: Def<'a>, y: bool) -> Def<'a> {
    let diff = |w| if y { b.ddy(w) } else { b.ddx(w) };
    if v.bits() == 16 {
        b.f2f16(diff(b.f2f32(v)))
    } else {
        diff(v)
    }
}

fn fpclass<'a>(b: Builder<'a>, x: Def<'a>, mask: u32) -> Def<'a> {
    let (mb, eb) = if x.bits() == 16 { (10, 5) } else { (23, 8) };
    let e = b.iand_imm(b.ushr_imm(x, mb), (1 << eb) - 1);
    let m = b.iand_imm(x, (1 << mb) - 1);
    let neg = b.ine_imm(b.ushr_imm(x, x.bits() - 1), 0);
    let emax = b.ieq_imm(e, (1 << eb) - 1);
    let ezero = b.ieq_imm(e, 0);
    let mzero = b.ieq_imm(m, 0);
    let nan = b.iand(emax, b.inot(mzero));
    let qbit = b.ine_imm(b.iand_imm(m, 1 << (mb - 1)), 0);
    // sNaN, qNaN, -inf, -normal, -subnormal, -0, +0, +subnormal, +normal, +inf.
    let classes = [
        b.iand(nan, b.inot(qbit)),
        b.iand(nan, qbit),
        b.iand(neg, b.iand(emax, mzero)),
        b.iand(neg, b.inot(b.or(emax, ezero))),
        b.iand(neg, b.iand(ezero, b.inot(mzero))),
        b.iand(neg, b.iand(ezero, mzero)),
        b.iand(b.inot(neg), b.iand(ezero, mzero)),
        b.iand(b.inot(neg), b.iand(ezero, b.inot(mzero))),
        b.iand(b.inot(neg), b.inot(b.or(emax, ezero))),
        b.iand(b.inot(neg), b.iand(emax, mzero)),
    ];
    let mut d = b.imm_false();
    if x.components() > 1 {
        d = b.imm_zero(x.components(), 1).predicate();
    }
    for (i, class) in classes.into_iter().enumerate() {
        if mask & (1 << i) != 0 {
            d = b.or(d, class);
        }
    }
    d.def()
}

pub(super) fn emit<'a>(b: Builder<'a>, probe: Intrinsic<'_>, a: &[Def<'a>]) -> Option<Def<'a>> {
    let Intrinsic {
        name,
        bits,
        mask,
        compared_fast_root,
        opencl,
        ..
    } = probe;
    let starts = |prefix: &str| name.starts_with(prefix);
    if starts("air.convert.")
        && name.len() > 16
        && let Some(d) = conversion(b, a[0], name, bits)
    {
        return Some(d);
    }
    if starts("air.unpack.unorm4x8.") && !name.contains(".srgb.") {
        let d = b.unpack_unorm_4x8(b.u2u32(a[0]));
        return Some(if bits == 16 { b.f2f16(d) } else { d });
    }
    if (starts("air.pack.") || starts("air.unpack."))
        && let Some(d) = reference::pack(b, name, a[0])
    {
        return Some(if bits == 16 && d.bits() == 32 && starts("air.unpack.") {
            b.f2f16(d)
        } else {
            d
        });
    }
    let widen = |x: Def<'a>| if x.bits() == 16 { b.f2f32(x) } else { x };
    let d = if starts("air.fwidth.") {
        b.fadd(
            b.fabs(derivative(b, a[0], false)),
            b.fabs(derivative(b, a[0], true)),
        )
    } else if starts("air.sqrt.") {
        let d = b.fsqrt(a[0]);
        if compared_fast_root {
            // Integers through 4096 have exactly representable fp32 squares.
            let c = b.fmin(b.fmax(d, b.imm_float(1.0)), b.imm_float(4096.0));
            let n = b.fround_even(c);
            b.bcsel(b.feq(b.fmul(n, n), a[0]), n, d)
        } else {
            d
        }
    } else if starts("air.rsqrt.") {
        b.frsq(a[0])
    } else if starts("air.fabs.") {
        b.fabs(a[0])
    } else if starts("air.abs.s.") {
        b.iabs(a[0])
    } else if starts("air.max.s.") {
        b.imax(a[0], a[1])
    } else if starts("air.max.u.") {
        b.umax(a[0], a[1])
    } else if starts("air.min.s.") {
        b.imin(a[0], a[1])
    } else if starts("air.min.u.") {
        b.umin(a[0], a[1])
    } else if starts("air.clamp.s.") {
        b.imin(b.imax(a[0], a[1]), a[2])
    } else if starts("air.clamp.u.") {
        b.umin(b.umax(a[0], a[1]), a[2])
    } else if starts("air.pack.unorm4x8.") {
        b.pack_unorm_4x8(widen(a[0]))
    } else if starts("air.pack.unorm.rgb565.") {
        let f = widen(a[0]);
        let u = b.rgb565_unorm(b.rgb(f));
        b.u2u(b.rgb565_pack(u), 16)
    } else if starts("air.pack.snorm4x8.") {
        b.pack_snorm_4x8(widen(a[0]))
    } else if starts("air.unpack.snorm4x8.") {
        let d = b.unpack_snorm_4x8(b.u2u32(a[0]));
        if bits == 16 { b.f2f16(d) } else { d }
    } else if name == "air.extract_bits.u.i32" {
        b.ubitfield_extract(a[0], a[1], a[2])
    } else if starts("air.reverse_bits.") {
        match a[0].bits() {
            32 => b.bitfield_reverse(a[0]),
            16 => b.u2u(b.ushr_imm(b.bitfield_reverse(b.u2u32(a[0])), 16), 16),
            8 => b.u2u(b.ushr_imm(b.bitfield_reverse(b.u2u32(a[0])), 24), 8),
            _ => return None,
        }
    } else if starts("air.rotate.") {
        let mask = u64::from(a[0].bits() - 1);
        let sh = b.iand_imm(reference::shift_count(b, a[1]), mask);
        let rsh = b.iand_imm(b.ineg(sh), mask);
        b.ior(b.ishl(a[0], sh), b.ushr(a[0], rsh))
    } else if starts("air.ctz.") {
        reference::count(b, a[0], Count::Ctz)
    } else if starts("air.clz.") {
        reference::count(b, a[0], Count::Clz)
    } else if starts("air.popcount.") {
        reference::count(b, a[0], Count::Popcount)
    } else if starts("air.floor.") {
        b.ffloor(a[0])
    } else if starts("air.ceil.") {
        b.fceil(a[0])
    } else if starts("air.trunc.") {
        b.ftrunc(a[0])
    } else if starts("air.rint.") {
        b.fround_even(a[0])
    } else if starts("air.round.") {
        let x = a[0];
        let t = b.ftrunc(x);
        let rem = b.fabs(b.fsub(x, t));
        let half = b.imm_float_n(0.5, x.bits());
        let one = b.imm_float_n(1.0, x.bits());
        let signed_one = b.ior(one, b.iand_imm(x, 1 << (x.bits() - 1)));
        b.fadd(
            t,
            b.bcsel(b.fge(rem, half), signed_one, b.imm_float_n(0.0, x.bits())),
        )
    } else if starts("air.fmod.") {
        b.fsub(a[0], b.fmul(a[1], b.ftrunc(b.fdiv(a[0], a[1]))))
    } else if starts("air.fract.") {
        b.ffract(a[0])
    } else if starts("air.log2.") {
        b.flog2(a[0])
    } else if starts("air.exp2.") {
        b.fexp2(a[0])
    } else if starts("air.ldexp.") {
        b.ldexp(a[0], b.i2i32(a[1]))
    } else if opencl && starts("air.pow.") {
        return math::math(b, b"pow", &a[..2], false);
    } else if starts("air.pow.") || starts("air.powr.") {
        b.fpow(a[0], a[1])
    } else if starts("air.exp.") {
        b.fexp2(b.fmul_imm(a[0], LOG2_E))
    } else if starts("air.exp10.") {
        b.fexp2(b.fmul_imm(a[0], LOG2_10))
    } else if starts("air.log.") {
        b.fmul_imm(b.flog2(a[0]), LN_2)
    } else if starts("air.log10.") {
        b.fmul_imm(b.flog2(a[0]), LOG10_2)
    } else if starts("llvm.is.fpclass.") {
        fpclass(b, a[0], mask)
    } else if starts("llvm.fmuladd.") || starts("llvm.fma.") {
        b.fadd(b.fmul(a[0], a[1]), a[2])
    } else if starts("llvm.fabs.") {
        b.fabs(a[0])
    } else if starts("llvm.copysign.") {
        let sign = 1 << (a[0].bits() - 1);
        b.ior(b.iand_imm(a[0], sign - 1), b.iand_imm(a[1], sign))
    } else if starts("llvm.minnum.") || starts("llvm.minimum.") {
        b.fmin(a[0], a[1])
    } else if starts("llvm.maxnum.") || starts("llvm.maximum.") {
        b.fmax(a[0], a[1])
    } else if starts("llvm.floor.") {
        b.ffloor(a[0])
    } else if starts("llvm.ceil.") {
        b.fceil(a[0])
    } else if starts("llvm.trunc.") {
        b.ftrunc(a[0])
    } else if starts("llvm.rint.") || starts("llvm.roundeven.") {
        b.fround_even(a[0])
    } else if starts("llvm.sqrt.") {
        b.fsqrt(a[0])
    } else if starts("air.sin.") {
        b.fsin(a[0])
    } else if starts("air.cos.") {
        b.fcos(a[0])
    } else if starts("air.atan2.") {
        b.atan2(a[0], a[1])
    } else if starts("air.acos.") || starts("air.asin.") {
        let x = a[0];
        let r = b.fsqrt(b.fsub(b.imm_float_n(1.0, x.bits()), b.fmul(x, x)));
        if starts("air.acos.") {
            b.atan2(r, x)
        } else {
            b.atan2(x, r)
        }
    } else if starts("air.tan.") {
        b.fdiv(b.fsin(a[0]), b.fcos(a[0]))
    } else if starts("air.tanh.") || starts("air.sinh.") || starts("air.cosh.") {
        reference::hyperbolic(b, a[0], name.as_bytes()[4])
    } else if starts("air.atanh.") {
        b.fmul_imm(
            b.flog2(b.fdiv(b.fadd_imm(a[0], 1.0), b.fsub_imm(1.0, a[0]))),
            0.5 * LN_2,
        )
    } else if starts("air.sinpi.") || starts("air.cospi.") || starts("air.tanpi.") {
        // Reduce to one period before multiplying by pi.
        let x = widen(a[0]);
        let x = b.fmul_imm(
            b.fsub(x, b.fmul_imm(b.fround_even(b.fmul_imm(x, 0.5)), 2.0)),
            PI,
        );
        let d = match name.as_bytes()[4] {
            b's' => b.fsin(x),
            b'c' => b.fcos(x),
            _ => b.fdiv(b.fsin(x), b.fcos(x)),
        };
        if a[0].bits() == 16 { b.f2f16(d) } else { d }
    } else if starts("air.is_uniform.") {
        b.imm_zero(a[0].components(), bits)
    } else if starts("llvm.usub.sat.") {
        b.isub(b.umax(a[0], a[1]), a[1])
    } else if starts("llvm.uadd.sat.") {
        b.iadd(b.umin(a[0], b.bit_not(a[1])), a[1])
    } else if starts("air.atan.") {
        b.atan(a[0])
    } else if starts("air.step.") {
        b.sge(a[1], a[0])
    } else if starts("air.fast_fmax.") || starts("air.fmax.") {
        b.fmax(a[0], a[1])
    } else if starts("air.fast_fmin.") || starts("air.fmin.") {
        b.fmin(a[0], a[1])
    } else if starts("air.fmax3.") {
        b.fmax(b.fmax(a[0], a[1]), a[2])
    } else if starts("air.fmin3.") {
        b.fmin(b.fmin(a[0], a[1]), a[2])
    } else if starts("llvm.umax.") {
        b.umax(a[0], a[1])
    } else if starts("llvm.umin.") {
        b.umin(a[0], a[1])
    } else if starts("llvm.smax.") {
        b.imax(a[0], a[1])
    } else if starts("llvm.smin.") {
        b.imin(a[0], a[1])
    } else if starts("llvm.abs.") {
        b.iabs(a[0])
    } else if starts("air.dot.") {
        b.fdot(a[0], a[1])
    } else if starts("air.fast_saturate.") || starts("air.saturate.") {
        b.fsat(a[0])
    } else if starts("air.fast_clamp.") || starts("air.clamp.") {
        b.fmin(b.fmax(a[0], a[1]), a[2])
    } else if starts("air.mix.") {
        b.flrp(a[0], a[1], a[2])
    } else if starts("air.fast_rsqrt.") {
        b.frsq(a[0])
    } else if starts("air.fast_fabs.") {
        b.fabs(a[0])
    } else if starts("air.fast_floor.") {
        b.ffloor(a[0])
    } else if starts("air.fast_fract.") {
        b.ffract(a[0])
    } else if starts("air.fast_pow.") {
        b.fpow(a[0], a[1])
    } else if starts("air.sign.") {
        b.fsign(a[0])
    } else if starts("air.dfdx.") {
        derivative(b, a[0], false)
    } else if starts("air.dfdy.") {
        derivative(b, a[0], true)
    } else if starts("air.fast_fma.") || starts("air.fma.") {
        b.fadd(b.fmul(a[0], a[1]), a[2])
    } else if starts("air.convert.f.f32.s.i32") || starts("air.convert.f.v") {
        if a[0].bits() == 1 {
            b.b2f32(a[0].predicate())
        } else {
            b.i2f32(a[0])
        }
    } else if starts("air.convert.s.i32.f.f32") {
        b.f2i32(a[0])
    } else if starts("air.any.") {
        b.bany(a[0].predicate()).def()
    } else if starts("air.all.") {
        b.ball(a[0].predicate()).def()
    } else {
        let (op, suffix) = name.strip_prefix("air.")?.split_once('.')?;
        if op.len() >= 32 || a.is_empty() {
            return None;
        }
        let used = math::operand_count(op.as_bytes(), a.len());
        return math::math(b, op.as_bytes(), &a[..used], suffix.starts_with("s."));
    };
    Some(d)
}
