//! Plain emit_inst operations at 0ba904a with the LLVM operand and type queries supplied by the fixture.
#![forbid(unsafe_code)]

use super::reference::{convert, shift_count};
use crate::llvm::ir::opcode::*;
use crate::nir::{Builder, Def, MAX_COMPONENTS};

pub(super) fn binary<'a>(b: Builder<'a>, op: u32, x: Def<'a>, y: Def<'a>) -> Option<Def<'a>> {
    Some(match op {
        FADD => b.fadd(x, y),
        FSUB => b.fsub(x, y),
        FMUL => b.fmul(x, y),
        FDIV => b.fdiv(x, y),
        ADD => b.iadd(x, y),
        SUB => b.isub(x, y),
        MUL => b.imul(x, y),
        AND => b.bit_and(x, y),
        OR => b.ior(x, y),
        XOR => b.ixor(x, y),
        SHL => b.ishl(x, shift_count(b, y)),
        LSHR => b.ushr(x, shift_count(b, y)),
        ASHR => b.ishr(x, shift_count(b, y)),
        UDIV => b.udiv(x, y),
        SDIV => b.idiv(x, y),
        UREM => b.umod(x, y),
        SREM => b.irem(x, y),
        FREM => b.frem(x, y),
        _ => return None,
    })
}

pub(super) fn unary<'a>(b: Builder<'a>, op: u32, s: Def<'a>, bits: u32) -> Option<Def<'a>> {
    Some(match op {
        FNEG => b.fneg(s),
        SI_TO_FP | UI_TO_FP | FP_TO_SI | FP_TO_UI => {
            let from = match op {
                SI_TO_FP => b's',
                UI_TO_FP => b'u',
                _ => b'f',
            };
            let to = match op {
                FP_TO_SI => b's',
                FP_TO_UI => b'u',
                _ => b'f',
            };
            convert(b, s, from, to, bits)
        }
        FP_EXT | FP_TRUNC => {
            if bits == 16 {
                b.f2f16(s)
            } else {
                b.f2f32(s)
            }
        }
        ZEXT | SEXT | TRUNC => {
            if s.bits() == 1 && bits == 1 {
                return Some(s);
            }
            if s.bits() == 1 {
                let value = b.b2i(s.predicate(), bits);
                if op == SEXT { b.ineg(value) } else { value }
            } else if bits == 1 {
                b.ine_imm(b.iand_imm(s, 1), 0).def()
            } else if op == SEXT {
                b.i2i(s, bits)
            } else {
                b.u2u(s, bits)
            }
        }
        _ => return None,
    })
}

pub(super) fn bitcast<'a>(
    b: Builder<'a>,
    x: Def<'a>,
    count: u32,
    bits: u32,
    source: u32,
    dest: u32,
) -> Option<Def<'a>> {
    if x.components() == count && x.bits() == bits {
        return Some(x);
    }
    let size = x.components() * x.bits();
    if size != count * bits || source != size || dest != count * bits {
        return None;
    }
    Some(b.bitcast_vector(x, bits))
}

pub(super) fn element<'a>(
    b: Builder<'a>,
    v: Def<'a>,
    scalar: Option<Def<'a>>,
    index: Option<Def<'a>>,
    lane: u32,
) -> Def<'a> {
    if let Some(s) = scalar {
        if let Some(i) = index {
            b.vector_insert(v, s, b.u2u32(i))
        } else {
            b.vector_insert_imm(v, s, lane)
        }
    } else if let Some(i) = index {
        b.vector_extract(v, b.u2u32(i))
    } else {
        b.channel(v, lane)
    }
}

pub(super) fn shuffle<'a>(b: Builder<'a>, x: Def<'a>, y: Def<'a>, mask: &[i32]) -> Def<'a> {
    let mut lanes = [x; MAX_COMPONENTS];
    for (i, &component) in mask.iter().enumerate() {
        lanes[i] = if component == -1 {
            b.undef(1, x.bits())
        } else if (component as u32) < x.components() {
            b.channel(x, component as u32)
        } else {
            b.channel(y, component as u32 - x.components())
        };
    }
    if mask.len() == 1 {
        lanes[0]
    } else {
        b.vector(&lanes[..mask.len()])
    }
}
