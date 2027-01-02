//! Prepare Metal bitcode and lower AIR calls and LLVM instructions to NIR.
#![forbid(unsafe_code)]

use crate::math::sign_of;
use crate::nir::passes::{Pass, Shader};
use crate::nir::{Builder, Def, Pred};
use core::f64::consts::LOG2_E;

pub(crate) mod analysis;
pub(crate) mod call;
pub(crate) mod compute;
pub(crate) mod constants;
mod emit;
pub(crate) mod flow;
pub(crate) mod imageblock;
pub(crate) mod instruction;
pub(crate) mod interface;
pub(crate) mod intrinsic;
pub(crate) mod opencl;
pub(crate) mod pointer;
pub(crate) mod simd;
pub(crate) mod specialize;
pub(crate) mod texture;
pub(crate) mod unroll;
mod values;

// The V3D compiler silently takes the low half of a 64-bit value. Split
// all such values and reject the shader if any remain after lowering.
pub(crate) fn lower_int64(shader: &mut Shader) -> bool {
    use Pass::*;
    shader.optimize(Ssa);
    shader.optimize(Scalar);
    // Any value is valid for undef. A constant can fold away.
    shader.zero_undef64();
    shader.optimize(ScalarPhis);

    for _ in 0..16 {
        let mut progress = false;
        for pass in [SplitPhis64, LowerInt64, Fold, Algebraic, Scalar, Copy, Dce] {
            progress |= shader.optimize(pass);
        }
        if !progress {
            break;
        }
    }
    !shader.has_64bit_defs()
}

// LLVM shift counts have the value's width. V3D itself widens narrow
// counts but NIR needs the low 32 bits before splitting a 64-bit shift.
pub(crate) fn shift_count<'a>(b: Builder<'a>, n: Def<'a>) -> Def<'a> {
    if n.bits() == 64 { b.u2u32(n) } else { n }
}

pub(crate) enum BitOp {
    Ctz,
    Clz,
    Popcount,
}

// Metal counts within the input type and returns the same width. V3D
// counts in 32 bits. For zero Metal returns the width, find_lsb returns -1.
pub(crate) fn bit_op<'a>(b: Builder<'a>, x: Def<'a>, op: BitOp) -> Def<'a> {
    let bits = x.bits();
    if bits == 64 {
        let lo = b.unpack_64_2x32_split_x(x);
        let hi = b.unpack_64_2x32_split_y(x);
        let count = match op {
            BitOp::Popcount => b.iadd(b.bit_count(lo), b.bit_count(hi)),
            BitOp::Clz => b.bcsel(b.ieq_imm(hi, 0), b.iadd_imm(b.uclz(lo), 32), b.uclz(hi)),
            BitOp::Ctz => b.bcsel(
                b.ieq_imm(lo, 0),
                b.bcsel(
                    b.ieq_imm(hi, 0),
                    b.imm_int(64),
                    b.iadd_imm(b.find_lsb(hi), 32),
                ),
                b.find_lsb(lo),
            ),
        };
        return b.u2u64(count);
    }

    let u = if bits < 32 { b.u2u32(x) } else { x };
    let count = match op {
        BitOp::Popcount => b.bit_count(u),
        BitOp::Clz if bits < 32 => b.isub(b.uclz(u), b.imm_int((32 - bits) as i32)),
        BitOp::Clz => b.uclz(u),
        BitOp::Ctz => b.bcsel(b.ieq_imm(u, 0), b.imm_int(bits as i32), b.find_lsb(u)),
    };
    if bits < 32 { b.u2u(count, bits) } else { count }
}

// Near zero the exponentials cancel. Keep the Cephes tanhf and Taylor
// sinh polynomials and the original order of NIR instruction emission.
pub(crate) fn hyperbolic<'a>(b: Builder<'a>, v: Def<'a>, which: u8) -> Def<'a> {
    let x = if v.bits() == 16 { b.f2f32(v) } else { v };
    let ax = b.fabs(x);
    let z = b.fmul(x, x);
    let result = if which == b't' {
        let e = b.fexp2(b.fmul_imm(ax, 2.0 * LOG2_E));
        let big = b.fsub_imm(1.0, b.fdiv(b.imm_float(2.0), b.fadd_imm(e, 1.0)));
        // Above 10 the exponential can overflow and tanh rounds to one.
        let big = sign_of(
            b,
            b.bcsel(b.fge(ax, b.imm_float(10.0)), b.imm_float(1.0), big),
            x,
        );
        let p = b.fadd_imm(b.fmul_imm(z, -5.70498872745e-3), 2.06390887954e-2);
        let p = b.fadd_imm(b.fmul(p, z), -5.37397155531e-2);
        let p = b.fadd_imm(b.fmul(p, z), 1.33314422036e-1);
        let p = b.fadd_imm(b.fmul(p, z), -3.33332819422e-1);
        b.bcsel(
            b.flt_imm(ax, 0.625),
            b.fadd(b.fmul(b.fmul(p, z), x), x),
            big,
        )
    } else {
        // Halve inside the exponent to avoid premature overflow.
        let k = b.fmul_imm(ax, LOG2_E);
        let ep = b.fexp2(b.fadd_imm(k, -1.0));
        let en = b.fexp2(b.fsub_imm(-1.0, k));
        if which == b'c' {
            b.fadd(ep, en)
        } else {
            let p = b.fadd_imm(b.fmul_imm(z, 1.0 / 5040.0), 1.0 / 120.0);
            let p = b.fadd_imm(b.fmul(p, z), 1.0 / 6.0);
            b.bcsel(
                b.flt_imm(ax, 1.0),
                b.fadd(b.fmul(b.fmul(p, z), x), x),
                sign_of(b, b.fsub(ep, en), x),
            )
        }
    };
    if v.bits() == 16 {
        b.f2f16(result)
    } else {
        result
    }
}

// Other formats are handled by intrinsic::emit. The original builder widens the
// operand before determining whether the format is handled here.
pub(crate) fn pack<'a>(b: Builder<'a>, name: &[u8], value: Def<'a>) -> Option<Def<'a>> {
    let (packing, format) = if let Some(format) = name.strip_prefix(b"air.pack.") {
        (true, format)
    } else {
        (false, name.strip_prefix(b"air.unpack.")?)
    };
    let v = if !packing {
        b.u2u32(value)
    } else if value.bits() == 16 {
        b.f2f32(value)
    } else {
        value
    };
    if !packing && format.starts_with(b"unorm.rgb565.") {
        let channel = |offset, width, scale| {
            b.fmul_imm(b.u2f32(b.ubitfield_extract_imm(v, offset, width)), scale)
        };
        return Some(b.vec3(
            channel(0, 5, 1.0 / 31.0),
            channel(5, 6, 1.0 / 63.0),
            channel(11, 5, 1.0 / 31.0),
        ));
    }
    if format.starts_with(b"snorm2x16.") {
        return Some(if packing {
            b.pack_snorm_2x16(v)
        } else {
            b.unpack_snorm_2x16(v)
        });
    }
    if format.starts_with(b"unorm2x16.") {
        return Some(if packing {
            b.pack_unorm_2x16(v)
        } else {
            b.unpack_unorm_2x16(v)
        });
    }
    if format.starts_with(b"unorm.rgb10a2.") {
        return Some(if packing {
            b.rgb10a2_pack(b.rgb10a2_unorm(v))
        } else {
            b.rgb10a2_float(b.rgb10a2_unpack(v))
        });
    }
    if format.starts_with(b"unorm4x8.srgb.") {
        let f = if packing {
            b.fsat(v)
        } else {
            b.unpack_unorm_4x8(v)
        };
        let rgb = b.rgb(f);
        let rgb = if packing {
            b.format_linear_to_srgb(rgb)
        } else {
            b.format_srgb_to_linear(rgb)
        };
        let rgba = b.vec4(
            b.channel(rgb, 0),
            b.channel(rgb, 1),
            b.channel(rgb, 2),
            b.channel(f, 3),
        );
        return Some(if packing {
            b.pack_unorm_4x8(rgba)
        } else {
            rgba
        });
    }
    None
}

// A relaxed optimizer can remove a self-comparison or fold two less-than
// tests into inequality. Test the IEEE encodings for NaN directly.
fn unordered<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>) -> Pred<'a> {
    let (magnitude, first_nan) = if x.bits() == 16 {
        (0x7fff, 0x7c01)
    } else {
        (0x7fff_ffff, 0x7f80_0001)
    };
    b.or(
        b.uge_imm(b.iand_imm(x, magnitude), first_nan),
        b.uge_imm(b.iand_imm(y, magnitude), first_nan),
    )
}

// Predicate numbers are checked against llvm-c/Core.h in air2nir_passes.cpp.
// Exact comparisons prevent select from turning into a NaN-dropping min/max.
pub(crate) fn fcmp<'a>(b: Builder<'a>, predicate: u32, x: Def<'a>, y: Def<'a>) -> Option<Pred<'a>> {
    b.exact(|| {
        Some(match predicate {
            0 => b.imm_false(),
            1 => b.feq(x, y), // OEQ
            2 => b.flt(y, x), // OGT
            3 => b.fge(x, y), // OGE
            4 => b.flt(x, y), // OLT
            5 => b.fge(y, x), // OLE
            6 | 9 => {
                // ONE, UEQ
                let equal_or_unordered = b.or(b.feq(x, y), unordered(b, x, y));
                if predicate == 6 {
                    b.inot(equal_or_unordered)
                } else {
                    equal_or_unordered
                }
            }
            7 => b.inot(unordered(b, x, y)), // ORD
            8 => unordered(b, x, y),         // UNO
            10 => b.inot(b.fge(y, x)),       // UGT
            11 => b.inot(b.flt(x, y)),       // UGE
            12 => b.inot(b.fge(x, y)),       // ULT
            13 => b.inot(b.flt(y, x)),       // ULE
            14 => b.fneu(x, y),              // UNE
            15 => b.imm_true(),
            _ => return None,
        })
    })
}

pub(crate) fn icmp<'a>(b: Builder<'a>, predicate: u32, x: Def<'a>, y: Def<'a>) -> Option<Pred<'a>> {
    Some(match predicate {
        32 => b.ieq(x, y),
        33 => b.ine(x, y),
        34 => b.ult(y, x),
        35 => b.uge(x, y),
        36 => b.ult(x, y),
        37 => b.uge(y, x),
        38 => b.ilt(y, x),
        39 => b.ige(x, y),
        40 => b.ilt(x, y),
        41 => b.ige(y, x),
        _ => return None,
    })
}

// The order matters. Unrolling exposes constant private indices, then
// dynamic accesses become selections before wide integer lowering.
pub(crate) fn finish(
    shader: &mut Shader,
    compute: bool,
    private_arrays: bool,
    subgroups: bool,
    int64: bool,
    gradients: bool,
) -> bool {
    if private_arrays {
        if compute {
            unroll::run(shader);
        }
        shader.optimize(Pass::Fold);
        shader.optimize(Pass::IndirectDerefs);
        shader.optimize(Pass::Ssa);
    }
    if subgroups {
        shader.optimize(Pass::Subgroups);
    }
    if int64 && !lower_int64(shader) {
        return false;
    }
    if gradients {
        // V3D takes a level only.
        shader.optimize(Pass::Gradients);
    }
    true
}

// A linked helper can itself reference another visible function. Resolve
// those before specializing, then let globalopt fold dead call sites before
// rejecting indirect calls the GPU cannot execute.
pub(crate) fn prepare(
    job: &mut crate::llvm::translate::Translation<'_>,
    declared: &mut [u64; crate::stitch::constants::LIMIT / 64],
) -> crate::llvm::translate::Result<()> {
    job.link()?;
    job.specialize(declared)?;
    job.inline_helpers()?;
    job.cleanup()
}

pub(crate) fn stage<'m>(
    module: &'m crate::llvm::Module,
    entry: crate::llvm::Value<'m>,
) -> crate::llvm::translate::Result<(u32, crate::llvm::Value<'m>, crate::llvm::Value<'m>)> {
    use crate::llvm::{MAX_OPS, Value};
    use crate::storage::Storage;
    // Match the first stage and the last matching record within that stage.
    for (stage, name) in [c"air.vertex", c"air.fragment", c"air.kernel"]
        .iter()
        .enumerate()
    {
        let storage = Storage::default();
        let nodes = module
            .named(name, &storage)
            .map_err(|_| Some(c"out of memory"))?;
        for node in nodes.iter().rev() {
            let mut args = [Value::default(); MAX_OPS];
            if let [function, outputs, inputs, ..] = node.record(&mut args)
                && *function == entry
            {
                return Ok((stage as u32, *inputs, *outputs));
            }
        }
    }
    Err(Some(c"function is not vertex, fragment, or kernel"))
}

// Read the decimal prefix of a vector or scalar type in an AIR intrinsic.
fn number(bytes: &[u8]) -> Option<(u32, &[u8])> {
    // scanf also treats vertical tab as whitespace.
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace() && *b != 0x0b)?;
    let bytes = &bytes[start..];
    let bytes = bytes.strip_prefix(b"+").unwrap_or(bytes);
    let count = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    let (digits, rest) = bytes.split_at(count);
    Some((core::str::from_utf8(digits).ok()?.parse().ok()?, rest))
}
