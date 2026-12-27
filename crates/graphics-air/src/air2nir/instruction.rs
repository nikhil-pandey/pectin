//! LLVM numeric constants, arithmetic, casts and vector lane operations.

use super::{intrinsic::convert, shift_count};
use crate::llvm::{Value, ir::opcode::*};
use crate::nir::{Builder, Def, MAX_COMPONENTS};

fn const_scalar<'a>(b: Builder<'a>, value: Value<'_>, bits: u32) -> Option<Def<'a>> {
    if let Some(number) = value.constant_float() {
        return matches!(bits, 16 | 32 | 64).then(|| b.imm_float_n(number, bits));
    }
    if let Some(number) = value.constant_uint() {
        return Some(match (bits, number) {
            (1, 0) => b.imm_false().def(),
            (1, _) => b.imm_true().def(),
            _ => b.imm_int_n(number, bits),
        });
    }
    if value.undef_or_poison() {
        return Some(b.undef(1, bits));
    }
    value.null_constant().then(|| b.imm_zero(1, bits))
}

pub(crate) fn numeric_constant<'a>(
    b: Builder<'a>,
    value: Value<'_>,
    width: u32,
    bits: u32,
) -> Option<Def<'a>> {
    if !value.is_vector() {
        return const_scalar(b, value, bits);
    }
    // Whole-vector undef and zero each emit one instruction. Other vectors,
    // including one-lane vectors, go through nir_vec in LLVM lane order.
    if value.undef_or_poison() {
        return Some(b.undef(width, bits));
    }
    if value.aggregate_zero() {
        return Some(b.imm_zero(width, bits));
    }
    let first = const_scalar(b, value.constant_element(0)?, bits)?;
    let mut lanes = [first; MAX_COMPONENTS];
    let result = lanes.get_mut(..width as usize)?;
    for (index, lane) in result.iter_mut().enumerate().skip(1) {
        *lane = const_scalar(b, value.constant_element(index as u32)?, bits)?;
    }
    Some(b.vector(result))
}

pub(crate) fn binary<'a>(b: Builder<'a>, op: u32, x: Def<'a>, y: Def<'a>) -> Option<Def<'a>> {
    Some(match op {
        ADD => b.iadd(x, y),
        FADD => b.fadd(x, y),
        SUB => b.isub(x, y),
        FSUB => b.fsub(x, y),
        MUL => b.imul(x, y),
        FMUL => b.fmul(x, y),
        UDIV => b.udiv(x, y),
        SDIV => b.idiv(x, y),
        FDIV => b.fdiv(x, y),
        UREM => b.umod(x, y),
        SREM => b.irem(x, y),
        FREM => b.frem(x, y),
        SHL => b.ishl(x, shift_count(b, y)),
        LSHR => b.ushr(x, shift_count(b, y)),
        ASHR => b.ishr(x, shift_count(b, y)),
        AND => b.bit_and(x, y),
        OR => b.ior(x, y),
        XOR => b.ixor(x, y),
        _ => return None,
    })
}

pub(crate) fn unary<'a>(b: Builder<'a>, op: u32, x: Def<'a>, bits: u32) -> Option<Def<'a>> {
    Some(match op {
        FNEG => b.fneg(x),
        SI_TO_FP => convert(b, x, b's', b'f', bits),
        UI_TO_FP => convert(b, x, b'u', b'f', bits),
        FP_TO_SI => convert(b, x, b'f', b's', bits),
        FP_TO_UI => convert(b, x, b'f', b'u', bits),
        FP_EXT | FP_TRUNC if bits == 16 => b.f2f16(x),
        FP_EXT | FP_TRUNC => b.f2f32(x),
        TRUNC | ZEXT | SEXT => match (x.bits(), bits) {
            (1, 1) => x,
            // A signed i1 true is -1. Truncation keeps only the low bit.
            (1, _) if op == SEXT => b.ineg(b.b2i(x.predicate(), bits)),
            (1, _) => b.b2i(x.predicate(), bits),
            (_, 1) => b.ine_imm(b.iand_imm(x, 1), 0).def(),
            _ if op == SEXT => b.i2i(x, bits),
            _ => b.u2u(x, bits),
        },
        _ => return None,
    })
}

pub(crate) fn bitcast<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    width: u32,
    bits: u32,
    source_size: u32,
    dest_size: u32,
) -> Option<Def<'a>> {
    if x.components() == width && x.bits() == bits {
        return Some(x);
    }
    // Narrowing i64 indices can discard bits required for a reinterpretation.
    // Mesa's nir_extract_bits also requires byte-sized or wider components.
    let size = x.components() * x.bits();
    if x.bits() < 8
        || bits < 8
        || size != width.checked_mul(bits)?
        || size != source_size
        || size != dest_size
    {
        return None;
    }
    Some(b.bitcast_vector(x, bits))
}

pub(crate) enum Index<'a> {
    Constant(u32),
    Dynamic(Def<'a>),
}

pub(crate) fn element<'a>(
    b: Builder<'a>,
    vector: Def<'a>,
    element: Option<Def<'a>>,
    index: Index<'a>,
) -> Option<Def<'a>> {
    Some(match (element, index) {
        (_, Index::Constant(i)) if i >= vector.components() => return None,
        (None, Index::Constant(i)) => b.channel(vector, i),
        (None, Index::Dynamic(i)) => b.vector_extract(vector, b.u2u32(i)),
        (Some(x), Index::Constant(i)) => b.vector_insert_imm(vector, x, i),
        // Mesa selects per lane. A dynamic index outside the vector leaves it unchanged.
        (Some(x), Index::Dynamic(i)) => b.vector_insert(vector, x, b.u2u32(i)),
    })
}

pub(crate) fn shuffle<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    y: Def<'a>,
    mask: &[i32],
    undef: i32,
) -> Option<Def<'a>> {
    let mut lanes = [x; MAX_COMPONENTS];
    let result = lanes.get_mut(..mask.len())?;
    for (lane, &index) in result.iter_mut().zip(mask) {
        if index == undef {
            *lane = b.undef(1, x.bits());
            continue;
        }
        let index = u32::try_from(index).ok()?;
        *lane = if index < x.components() {
            b.channel(x, index)
        } else if index - x.components() < y.components() {
            b.channel(y, index - x.components())
        } else {
            return None;
        };
    }
    match result {
        [single] => Some(*single),
        [] => None,
        lanes => Some(b.vector(lanes)),
    }
}
