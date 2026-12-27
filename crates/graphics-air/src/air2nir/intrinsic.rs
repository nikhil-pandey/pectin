//! Arithmetic in emit_call, after LLVM operand lookup and name normalization.

use super::{BitOp, bit_op, hyperbolic, pack, shift_count};
use crate::math;
use crate::nir::{Builder, Def, Pred};
use core::f64::consts::{LN_2, LOG2_10, LOG2_E, LOG10_2, PI};

pub(crate) struct Call {
    pub bits: u32,
    pub width: u32,
    pub fpclass_mask: u32,
    pub compared_fast_root: bool,
    pub opencl: bool,
}

// Both AIR conversion calls and LLVM casts use Metal's boolean conversions.
pub(crate) fn convert<'a>(b: Builder<'a>, x: Def<'a>, from: u8, to: u8, bits: u32) -> Def<'a> {
    match (x.bits(), bits, from, to) {
        (1, 1, _, _) => x,
        (n, 1, b'f', _) => b.fneu(x, b.imm_float_n(0.0, n)).def(),
        (n, 1, _, _) => b.ine(x, b.imm_int_n(0, n)).def(),
        (1, _, _, b'f') => b.b2f(x.predicate(), bits),
        (1, _, _, _) => b.b2i(x.predicate(), bits),
        (_, _, b'f', b'f') => b.f2f(x, bits),
        (_, _, b'f', b's') => b.f2i(x, bits),
        (_, _, b'f', _) => b.f2u(x, bits),
        (_, _, b's', b'f') => b.i2f(x, bits),
        (_, _, _, b'f') => b.u2f(x, bits),
        (_, _, b's', _) => b.i2i(x, bits),
        _ => b.u2u(x, bits),
    }
}

fn conversion<'a>(b: Builder<'a>, x: Def<'a>, suffix: &[u8], bits: u32) -> Option<Def<'a>> {
    // .<destination kind>.<type>.<source kind>.<type>[.sat][.rt*]
    let to = *suffix.get(1)?;
    let source = suffix.get(3..)?;
    let dot = source.iter().position(|&c| c == b'.')?;
    let from = *source.get(dot + 1)?;
    let valid = |kind| matches!(kind, b'f' | b's' | b'u');
    if suffix.len() <= 5 || !valid(from) || !valid(to) {
        return None;
    }
    if to != b'f' {
        let clamp = suffix.windows(4).any(|s| s == b".sat");
        if from != b'f' && clamp {
            return Some(math::int_sat(b, x, from == b's', to == b's', bits));
        }
        if from == b'f' && x.bits() == 32 {
            let round = suffix
                .windows(3)
                .position(|s| s == b".rt")
                .map_or(b'z', |i| suffix.get(i + 3).copied().unwrap_or(0));
            if round != b'z' || clamp {
                return Some(math::float_to_int(b, x, round, to == b's', bits));
            }
        }
    }
    Some(convert(b, x, from, to, bits))
}

fn widen_half<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    if x.bits() == 16 { b.f2f32(x) } else { x }
}

fn narrow_half<'a>(b: Builder<'a>, x: Def<'a>, bits: u32) -> Def<'a> {
    if bits == 16 { b.f2f16(x) } else { x }
}

fn format<'a>(b: Builder<'a>, name: &[u8], x: Def<'a>, bits: u32) -> Option<Def<'a>> {
    if name.starts_with(b"air.unpack.unorm4x8.") && !name.windows(6).any(|s| s == b".srgb.") {
        return Some(narrow_half(b, b.unpack_unorm_4x8(b.u2u32(x)), bits));
    }
    // Keep any conversions emitted by the first lookup even on a miss.
    if let Some(result) = pack(b, name, x) {
        return Some(if name.starts_with(b"air.unpack.") && result.bits() == 32 {
            narrow_half(b, result, bits)
        } else {
            result
        });
    }
    if name.starts_with(b"air.pack.unorm4x8.") {
        Some(b.pack_unorm_4x8(widen_half(b, x)))
    } else if name.starts_with(b"air.pack.unorm.rgb565.") {
        // M5 Max pack565 places the saturated, nearest-rounded x in bits
        // 4:0, y in 10:5 and z in 15:11.
        let rgb = b.rgb(widen_half(b, x));
        Some(b.u2u(b.rgb565_pack(b.rgb565_unorm(rgb)), 16))
    } else if name.starts_with(b"air.pack.snorm4x8.") {
        Some(b.pack_snorm_4x8(widen_half(b, x)))
    } else if name.starts_with(b"air.unpack.snorm4x8.") {
        Some(narrow_half(b, b.unpack_snorm_4x8(b.u2u32(x)), bits))
    } else {
        None
    }
}

fn derivative<'a>(b: Builder<'a>, x: Def<'a>, y: bool) -> Def<'a> {
    // FDX/FDY difference full registers. A half lives in the low 16 bits
    // and nir_lower_bit_size does not widen these two intrinsics.
    let v = widen_half(b, x);
    narrow_half(b, if y { b.ddy(v) } else { b.ddx(v) }, x.bits())
}

fn sqrt<'a>(b: Builder<'a>, x: Def<'a>, compared: bool) -> Def<'a> {
    let root = b.fsqrt(x);
    if !compared {
        return root;
    }
    // On V3D rcp(rsqrt(x)) may be one ulp low. For integers 1..=4096
    // squaring is exact in fp32, so only correct a proven perfect square.
    let clamped = b.fmin(b.fmax(root, b.imm_float(1.0)), b.imm_float(4096.0));
    let n = b.fround_even(clamped);
    b.bcsel(b.feq(b.fmul(n, n), x), n, root)
}

fn round<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
    // Halfway cases go away from zero. Comparing the fractional part
    // avoids rounding 0.49999997 + 0.5 up to one.
    let t = b.ftrunc(x);
    let distance = b.fabs(b.fsub(x, t));
    let half = b.imm_float_n(0.5, x.bits());
    let one = b.imm_float_n(1.0, x.bits());
    let signed_one = b.ior(one, b.iand_imm(x, 1 << (x.bits() - 1)));
    b.fadd(
        t,
        b.bcsel(
            b.fge(distance, half),
            signed_one,
            b.imm_float_n(0.0, x.bits()),
        ),
    )
}

fn fpclass<'a>(b: Builder<'a>, x: Def<'a>, mask: u32) -> Pred<'a> {
    let (fraction_bits, max_exponent) = if x.bits() == 16 { (10, 31) } else { (23, 255) };
    let e = b.iand_imm(b.ushr_imm(x, fraction_bits), max_exponent);
    let m = b.iand_imm(x, (1 << fraction_bits) - 1);
    let neg = b.ine_imm(b.ushr_imm(x, x.bits() - 1), 0);
    let emax = b.ieq_imm(e, max_exponent);
    let ezero = b.ieq_imm(e, 0);
    let mzero = b.ieq_imm(m, 0);
    let nan = b.iand(emax, b.inot(mzero));
    let quiet = b.ine_imm(b.iand_imm(m, 1 << (fraction_bits - 1)), 0);
    // LLVM mask order is sNaN, qNaN, -inf, -normal, -subnormal, -0,
    // +0, +subnormal, +normal, +inf. Preserve emission order for every mask.
    let classes = [
        b.iand(nan, b.inot(quiet)),
        b.iand(nan, quiet),
        b.iand(neg, b.iand(emax, mzero)),
        b.iand(neg, b.inot(b.or(emax, ezero))),
        b.iand(neg, b.iand(ezero, b.inot(mzero))),
        b.iand(neg, b.iand(ezero, mzero)),
        b.iand(b.inot(neg), b.iand(ezero, mzero)),
        b.iand(b.inot(neg), b.iand(ezero, b.inot(mzero))),
        b.iand(b.inot(neg), b.inot(b.or(emax, ezero))),
        b.iand(b.inot(neg), b.iand(emax, mzero)),
    ];
    let mut result = b.imm_false();
    if x.components() > 1 {
        result = b.imm_zero(x.components(), 1).predicate();
    }
    for (index, class) in classes.into_iter().enumerate() {
        if mask & (1 << index) != 0 {
            result = b.or(result, class);
        }
    }
    result
}

fn trig_pi<'a>(b: Builder<'a>, x: Def<'a>, op: &[u8]) -> Def<'a> {
    // Reduce to one period before multiplying so large inputs keep their fraction.
    let wide = widen_half(b, x);
    let periods = b.fround_even(b.fmul_imm(wide, 0.5));
    let radians = b.fmul_imm(b.fsub(wide, b.fmul_imm(periods, 2.0)), PI);
    let value = match op {
        b"air.sinpi" => b.fsin(radians),
        b"air.cospi" => b.fcos(radians),
        _ => b.fdiv(b.fsin(radians), b.fcos(radians)),
    };
    narrow_half(b, value, x.bits())
}

pub(crate) fn emit<'a>(
    b: Builder<'a>,
    name: &[u8],
    args: &[Def<'a>],
    call: Call,
) -> Option<Def<'a>> {
    let prefix = if name.starts_with(b"air.") { 4 } else { 5 };
    let end = prefix + name.get(prefix..)?.iter().position(|&c| c == b'.')?;
    let (op, suffix) = name.split_at(end);
    if op == b"air.is_uniform" {
        // This only selects between equivalent implementations. Zero means unknown.
        return Some(b.imm_zero(call.width, call.bits));
    }
    let x = *args.first()?;
    let y = args.get(1).copied();
    let z = args.get(2).copied();
    match op {
        b"air.convert" => {
            if let Some(result) = conversion(b, x, suffix, call.bits) {
                return Some(result);
            }
        }
        b"air.pack" | b"air.unpack" => {
            if let Some(result) = format(b, name, x, call.bits) {
                return Some(result);
            }
        }
        _ => {}
    }
    Some(match op {
        b"air.dfdx" => derivative(b, x, false),
        b"air.dfdy" => derivative(b, x, true),
        b"air.fwidth" => b.fadd(
            b.fabs(derivative(b, x, false)),
            b.fabs(derivative(b, x, true)),
        ),
        b"air.sqrt" => sqrt(b, x, call.compared_fast_root),
        b"llvm.sqrt" => b.fsqrt(x),
        b"air.rsqrt" | b"air.fast_rsqrt" => b.frsq(x),
        b"air.fabs" | b"air.fast_fabs" | b"llvm.fabs" => b.fabs(x),
        b"air.abs" if suffix.starts_with(b".s.") => b.iabs(x),
        b"llvm.abs" => b.iabs(x),
        b"air.max" if suffix.starts_with(b".s.") => b.imax(x, y?),
        b"air.max" if suffix.starts_with(b".u.") => b.umax(x, y?),
        b"air.min" if suffix.starts_with(b".s.") => b.imin(x, y?),
        b"air.min" if suffix.starts_with(b".u.") => b.umin(x, y?),
        b"llvm.smax" => b.imax(x, y?),
        b"llvm.umax" => b.umax(x, y?),
        b"llvm.smin" => b.imin(x, y?),
        b"llvm.umin" => b.umin(x, y?),
        b"air.clamp" if suffix.starts_with(b".s.") => b.imin(b.imax(x, y?), z?),
        b"air.clamp" if suffix.starts_with(b".u.") => b.umin(b.umax(x, y?), z?),
        b"air.extract_bits" if suffix == b".u.i32" => b.ubitfield_extract(x, y?, z?),
        b"air.reverse_bits" => match x.bits() {
            32 => b.bitfield_reverse(x),
            bits @ (8 | 16) => b.u2u(b.ushr_imm(b.bitfield_reverse(b.u2u32(x)), 32 - bits), bits),
            _ => return None,
        },
        b"air.rotate" => {
            let mask = u64::from(x.bits() - 1);
            let left = b.iand_imm(shift_count(b, y?), mask);
            let right = b.iand_imm(b.ineg(left), mask);
            b.ior(b.ishl(x, left), b.ushr(x, right))
        }
        b"air.ctz" => bit_op(b, x, BitOp::Ctz),
        b"air.clz" => bit_op(b, x, BitOp::Clz),
        b"air.popcount" => bit_op(b, x, BitOp::Popcount),
        b"air.floor" | b"air.fast_floor" | b"llvm.floor" => b.ffloor(x),
        b"air.ceil" | b"llvm.ceil" => b.fceil(x),
        b"air.trunc" | b"llvm.trunc" => b.ftrunc(x),
        b"air.rint" | b"llvm.rint" | b"llvm.roundeven" => b.fround_even(x),
        b"air.round" => round(b, x),
        b"air.fmod" => b.fsub(x, b.fmul(y?, b.ftrunc(b.fdiv(x, y?)))),
        b"air.fract" | b"air.fast_fract" => b.ffract(x),
        b"air.log2" => b.flog2(x),
        b"air.exp2" => b.fexp2(x),
        b"air.ldexp" => b.ldexp(x, b.i2i32(y?)),
        b"air.pow" if call.opencl => return math::math(b, b"pow", &[x, y?], false),
        b"air.pow" | b"air.powr" | b"air.fast_pow" => b.fpow(x, y?),
        b"air.exp" => b.fexp2(b.fmul_imm(x, LOG2_E)),
        b"air.exp10" => b.fexp2(b.fmul_imm(x, LOG2_10)),
        b"air.log" => b.fmul_imm(b.flog2(x), LN_2),
        b"air.log10" => b.fmul_imm(b.flog2(x), LOG10_2),
        b"llvm.is" if suffix.starts_with(b".fpclass.") => fpclass(b, x, call.fpclass_mask).def(),
        // V3D has no fused multiply-add. Emit separate half operations too.
        b"llvm.fmuladd" | b"llvm.fma" | b"air.fast_fma" | b"air.fma" => b.fadd(b.fmul(x, y?), z?),
        b"llvm.copysign" => {
            let sign = 1 << (x.bits() - 1);
            b.ior(b.iand_imm(x, sign - 1), b.iand_imm(y?, sign))
        }
        b"llvm.minnum" | b"llvm.minimum" | b"air.fast_fmin" | b"air.fmin" => b.fmin(x, y?),
        b"llvm.maxnum" | b"llvm.maximum" | b"air.fast_fmax" | b"air.fmax" => b.fmax(x, y?),
        b"air.sin" => b.fsin(x),
        b"air.cos" => b.fcos(x),
        b"air.atan2" => b.atan2(x, y?),
        b"air.acos" | b"air.asin" => {
            let r = b.fsqrt(b.fsub(b.imm_float_n(1.0, x.bits()), b.fmul(x, x)));
            if op == b"air.acos" {
                b.atan2(r, x)
            } else {
                b.atan2(x, r)
            }
        }
        b"air.tan" => b.fdiv(b.fsin(x), b.fcos(x)),
        b"air.tanh" | b"air.sinh" | b"air.cosh" => hyperbolic(b, x, op[4]),
        b"air.atanh" => {
            let ratio = b.fdiv(b.fadd_imm(x, 1.0), b.fsub_imm(1.0, x));
            b.fmul_imm(b.flog2(ratio), 0.5 * LN_2)
        }
        b"air.sinpi" | b"air.cospi" | b"air.tanpi" => trig_pi(b, x, op),
        b"llvm.usub" if suffix.starts_with(b".sat.") => b.isub(b.umax(x, y?), y?),
        b"llvm.uadd" if suffix.starts_with(b".sat.") => b.iadd(b.umin(x, b.bit_not(y?)), y?),
        b"air.atan" => b.atan(x),
        b"air.step" => b.sge(y?, x),
        b"air.fmax3" => b.fmax(b.fmax(x, y?), z?),
        b"air.fmin3" => b.fmin(b.fmin(x, y?), z?),
        b"air.dot" => b.fdot(x, y?),
        b"air.fast_saturate" | b"air.saturate" => b.fsat(x),
        b"air.fast_clamp" | b"air.clamp" => b.fmin(b.fmax(x, y?), z?),
        b"air.mix" => b.flrp(x, y?, z?),
        b"air.sign" => b.fsign(x),
        b"air.convert" if suffix.starts_with(b".f.f32.s.i32") || suffix.starts_with(b".f.v") => {
            if x.bits() == 1 {
                b.b2f32(x.predicate())
            } else {
                b.i2f32(x)
            }
        }
        b"air.convert" if suffix.starts_with(b".s.i32.f.f32") => b.f2i32(x),
        b"air.any" => b.bany(x.predicate()).def(),
        b"air.all" => b.ball(x.predicate()).def(),
        _ => {
            // Preserve the 32-byte operation name limit in the native lookup.
            let function = op.strip_prefix(b"air.")?;
            if function.len() >= 32 {
                return None;
            }
            let used = math::operand_count(function, args.len());
            return math::math(b, function, &args[..used], suffix.starts_with(b".s."));
        }
    })
}
