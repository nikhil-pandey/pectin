//! Original AIR lowering inputs, in comparison order.
#![forbid(unsafe_code)]

use super::{Count, Intrinsic, Operation, PointerOp, pointer};
use crate::llvm::ir::opcode::*;
use std::format;

const BITS: [u32; 5] = [1, 8, 16, 32, 64];
type Compare<'a> = dyn FnMut(u32, u32, Operation<'_>) + 'a;

fn instructions(compare: &mut Compare<'_>, width: u32, bits: u32) {
    use Operation::{Binary, Bitcast, Element, Shuffle, Unary};
    let mut emit = |op| compare(width, bits, op);
    for op in [
        ADD, SUB, MUL, UDIV, SDIV, UREM, SREM, SHL, LSHR, ASHR, AND, OR, XOR,
    ] {
        if bits != 1 || op >= AND {
            emit(Binary(op));
        }
    }
    if matches!(bits, 16 | 32) {
        for op in [FADD, FSUB, FMUL, FDIV, FREM] {
            emit(Binary(op));
        }
        emit(Unary(FNEG, bits));
        emit(if bits == 16 {
            Unary(FP_EXT, 32)
        } else {
            Unary(FP_TRUNC, 16)
        });
    }
    for to in BITS {
        if matches!(to, 16 | 32) {
            emit(Unary(SI_TO_FP, to));
            emit(Unary(UI_TO_FP, to));
        }
        if matches!(bits, 16 | 32) {
            emit(Unary(FP_TO_SI, to));
            emit(Unary(FP_TO_UI, to));
        }
        if to <= bits {
            emit(Unary(TRUNC, to));
        }
        if to >= bits {
            emit(Unary(SEXT, to));
            emit(Unary(ZEXT, to));
        }
        let size = width * bits;
        let count = size / to;
        // Mesa's nir_num_components_valid includes five-component vectors.
        if bits >= 8 && to >= 8 && size.is_multiple_of(to) && matches!(count, 1..=5 | 8 | 16) {
            emit(Bitcast {
                count,
                bits: to,
                source: size,
                dest: size,
            });
        }
    }
    for insert in [false, true] {
        for lane in 0..width {
            emit(Element {
                lane,
                index_bits: 0,
                insert,
            });
        }
        for index_bits in [16, 32, 64] {
            emit(Element {
                lane: 0,
                index_bits,
                insert,
            });
        }
    }
    // Cross the input boundary and include undefined lanes.
    for start in 0..=2 * width {
        emit(Shuffle { start, count: 1 });
        emit(Shuffle {
            start,
            count: width,
        });
    }
}

fn intrinsic(name: &str, count: usize, bits: u32) -> Operation<'_> {
    Operation::Intrinsic(Intrinsic {
        name,
        count,
        bits,
        ..Intrinsic::default()
    })
}

fn intrinsics(compare: &mut Compare<'_>, width: u32, bits: u32) {
    if bits == 1 {
        compare(width, bits, intrinsic("air.any.", 1, 0));
        compare(width, bits, intrinsic("air.all.", 1, 0));
        return;
    }
    for &(name, count) in INTEGERS {
        compare(width, bits, intrinsic(name, count, 0));
    }
    if !matches!(bits, 16 | 32) {
        return;
    }
    for &(name, count) in FLOATS {
        compare(width, bits, intrinsic(name, count, 0));
    }
    compare(width, bits, intrinsic("air.is_uniform.", 1, 1));
    compare(
        width,
        bits,
        Operation::Intrinsic(Intrinsic {
            name: "air.pow.",
            count: 2,
            opencl: true,
            ..Intrinsic::default()
        }),
    );
    for mask in [0, 1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 0x3ff] {
        compare(
            width,
            bits,
            Operation::Intrinsic(Intrinsic {
                name: "llvm.is.fpclass.",
                count: 2,
                bits: 1,
                mask,
                ..Intrinsic::default()
            }),
        );
    }
}

fn conversions(compare: &mut Compare<'_>, width: u32, from: u32, to: u32) {
    for [src, dst] in [
        *b"ss", *b"su", *b"us", *b"uu", *b"sf", *b"uf", *b"fs", *b"fu", *b"ff",
    ] {
        if (src == b'f' && !matches!(from, 16 | 32)) || (dst == b'f' && !matches!(to, 16 | 32)) {
            continue;
        }
        compare(width, from, Operation::Convert(src, dst, to));
        let kind = |k| if k == b'f' { 'f' } else { 'i' };
        let name = format!(
            "air.convert.{}.{}{to}.{}.{}{from}",
            dst as char,
            kind(dst),
            src as char,
            kind(src)
        );
        compare(width, from, intrinsic(&name, 1, to));
    }
}

pub(super) fn visit(mut compare: impl FnMut(u32, u32, Operation<'_>)) {
    use Operation::{Bitcast, Fcmp, Hyperbolic, Icmp, Pack, Pointer, Shift};
    for left in 0..pointer::ROOTS {
        for right in 0..pointer::ROOTS {
            let mut pair = |op| compare(1, 32, Pointer { left, right, op });
            for predicate in 32..=41 {
                pair(PointerOp::Compare(predicate));
            }
            pair(PointerOp::Select);
            if pointer::is_memory(pointer::root(left)) {
                pair(PointerOp::Phi);
            }
        }
    }
    for width in [1, 2, 3, 4, 8, 16] {
        for bits in BITS {
            instructions(&mut compare, width, bits);
            intrinsics(&mut compare, width, bits);
            for to in BITS {
                conversions(&mut compare, width, bits, to);
            }
            for predicate in 32..=41 {
                compare(width, bits, Icmp(predicate));
            }
            if bits == 1 {
                continue;
            }
            compare(width, bits, Shift);
            for kind in [Count::Ctz, Count::Clz, Count::Popcount] {
                compare(width, bits, Operation::Count(kind));
            }
            if !matches!(bits, 16 | 32) {
                continue;
            }
            for predicate in 0..=15 {
                compare(width, bits, Fcmp(predicate));
            }
            for kind in *b"sct" {
                compare(width, bits, Hyperbolic(kind));
            }
        }
    }
    compare(1, 32, Icmp(42));
    compare(1, 32, Fcmp(16));
    // A narrowed i64 cannot be repacked into a different shape.
    for (bits, source, dest) in [(32, 64, 64), (16, 64, 32), (16, 32, 64)] {
        compare(
            1,
            32,
            Bitcast {
                count: 2,
                bits,
                source,
                dest,
            },
        );
    }
    for &(name, width) in FORMATS {
        for bits in [16, 32] {
            compare(width, bits, Pack(name));
            compare(width, bits, intrinsic(name, 1, bits));
        }
    }
    for bits in [16, 32] {
        compare(3, bits, intrinsic("air.pack.unorm.rgb565.", 1, 16));
        compare(4, bits, intrinsic("air.pack.unorm4x8.", 1, 32));
        compare(4, bits, intrinsic("air.pack.snorm4x8.", 1, 32));
        compare(1, 32, intrinsic("air.unpack.unorm4x8.", 1, bits));
        compare(1, 32, intrinsic("air.unpack.snorm4x8.", 1, bits));
    }
    compare(
        1,
        32,
        Operation::Intrinsic(Intrinsic {
            name: "air.sqrt.f32",
            count: 1,
            compared_fast_root: true,
            ..Intrinsic::default()
        }),
    );
    compare(1, 32, intrinsic("air.extract_bits.u.i32", 3, 0));
    compare(1, 32, intrinsic("air.mad24.s.i32", 4, 0));
    compare(4, 32, intrinsic("air.convert.s.v4i8.u.v4i32.sat", 1, 8));
    compare(4, 32, intrinsic("air.convert.u.v4i16.f.v4f32.sat", 1, 16));
    for round in ["rte", "rtp", "rtn", "rtz"] {
        let name = format!("air.convert.s.i32.f.f32.{round}");
        compare(1, 32, intrinsic(&name, 1, 32));
    }
    compare(1, 32, intrinsic("air.unsupported.f32", 0, 0));
    compare(2, 16, intrinsic("llvm.unknown.v2f16", 1, 0));
}

const FLOATS: &[(&str, usize)] = &[
    ("air.fwidth.", 1),
    ("air.dfdx.", 1),
    ("air.dfdy.", 1),
    ("air.sqrt.", 1),
    ("air.rsqrt.", 1),
    ("air.fabs.", 1),
    ("air.floor.", 1),
    ("air.ceil.", 1),
    ("air.trunc.", 1),
    ("air.rint.", 1),
    ("air.round.", 1),
    ("air.fmod.", 2),
    ("air.fract.", 1),
    ("air.log2.", 1),
    ("air.exp2.", 1),
    ("air.ldexp.", 2),
    ("air.pow.", 2),
    ("air.powr.", 2),
    ("air.exp.", 1),
    ("air.exp10.", 1),
    ("air.log.", 1),
    ("air.log10.", 1),
    ("air.sin.", 1),
    ("air.cos.", 1),
    ("air.atan2.", 2),
    ("air.acos.", 1),
    ("air.asin.", 1),
    ("air.tan.", 1),
    ("air.tanh.", 1),
    ("air.sinh.", 1),
    ("air.cosh.", 1),
    ("air.atanh.", 1),
    ("air.sinpi.", 1),
    ("air.cospi.", 1),
    ("air.tanpi.", 1),
    ("air.atan.", 1),
    ("air.step.", 2),
    ("air.fmax.", 2),
    ("air.fmin.", 2),
    ("air.fmax3.", 3),
    ("air.fmin3.", 3),
    ("air.dot.", 2),
    ("air.saturate.", 1),
    ("air.clamp.", 3),
    ("air.mix.", 3),
    ("air.sign.", 1),
    ("air.fma.", 3),
    ("air.hypot.", 2),
    ("llvm.fmuladd.", 3),
    ("llvm.fma.", 3),
    ("llvm.fabs.", 1),
    ("llvm.copysign.", 2),
    ("llvm.minnum.", 2),
    ("llvm.minimum.", 2),
    ("llvm.maxnum.", 2),
    ("llvm.maximum.", 2),
    ("llvm.floor.", 1),
    ("llvm.ceil.", 1),
    ("llvm.trunc.", 1),
    ("llvm.rint.", 1),
    ("llvm.roundeven.", 1),
    ("llvm.sqrt.", 1),
];

const INTEGERS: &[(&str, usize)] = &[
    ("air.abs.s.", 1),
    ("air.max.s.", 2),
    ("air.max.u.", 2),
    ("air.min.s.", 2),
    ("air.min.u.", 2),
    ("air.clamp.s.", 3),
    ("air.clamp.u.", 3),
    ("air.reverse_bits.", 1),
    ("air.rotate.", 2),
    ("air.ctz.", 1),
    ("air.clz.", 1),
    ("air.popcount.", 1),
    ("llvm.usub.sat.", 2),
    ("llvm.uadd.sat.", 2),
    ("llvm.umax.", 2),
    ("llvm.umin.", 2),
    ("llvm.smax.", 2),
    ("llvm.smin.", 2),
    ("llvm.abs.", 1),
    ("air.add_sat.s.", 2),
];

const FORMATS: &[(&str, u32)] = &[
    ("air.pack.snorm2x16.", 2),
    ("air.unpack.snorm2x16.", 1),
    ("air.pack.unorm2x16.", 2),
    ("air.unpack.unorm2x16.", 1),
    ("air.pack.unorm.rgb10a2.", 4),
    ("air.unpack.unorm.rgb10a2.", 1),
    ("air.pack.unorm4x8.srgb.", 4),
    ("air.unpack.unorm4x8.srgb.", 1),
    ("air.unpack.unorm.rgb565.", 1),
    ("air.pack.unknown.", 4),
    ("air.unpack.unknown.", 1),
];
