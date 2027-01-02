//! FCMA and FHM operand selection from kernel/translation/complex_float.h
//! at 1c256e0, derived from Cam396's Project Malum.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

use crate::float::{Operands, Vector};

const FPCR_FZ16: u32 = 1 << 19;
// DN, FZ, RMode and FZ16, excluding trap enables.
const FPCR_ARITHMETIC: u32 = (15 << 22) | FPCR_FZ16;

// Keep the discriminants of enum complex_operation for the Mac workload.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Operation {
    None,
    Multiply,
    MultiplyElement,
    Add,
    WidenMultiply,
    WidenMultiplyElement,
}

// Positions of the FMLA and FADD groups in complex_float.S.
#[repr(u32)]
pub enum VectorOperation {
    MultiplyAdd,
    Add,
}

pub fn operation(word: u32) -> Operation {
    let q = word & (1 << 30) != 0;
    let size = (word >> 22) & 3;
    if matches!(word & 0xbf60_fc00, 0x0e20_ec00 | 0x2e20_cc00) {
        return Operation::WidenMultiply;
    }
    if matches!(word & 0xbfc0_b400, 0x0f80_0000 | 0x2f80_8000) {
        return Operation::WidenMultiplyElement;
    }
    if word & 0xbf20_e400 == 0x2e00_c400 || word & 0xbf20_ec00 == 0x2e00_e400 {
        if size == 0 || (size == 3 && !q) {
            return Operation::None;
        }
        return if word & (1 << 13) != 0 {
            Operation::Add
        } else {
            Operation::Multiply
        };
    }
    if word & 0xbf00_9400 == 0x2f00_1000 {
        let high = word & (1 << 11) != 0;
        let low = word & (1 << 21) != 0;
        if (size == 1 && (!high || q)) || (size == 2 && !low && q) {
            return Operation::MultiplyElement;
        }
    }
    Operation::None
}

#[cfg(target_os = "none")]
pub fn vm(word: u32) -> Option<u32> {
    match operation(word) {
        Operation::None => None,
        // FMLAL by element uses bit 20 of the register field for the index.
        Operation::WidenMultiplyElement => Some((word >> 16) & 15),
        _ => Some((word >> 16) & 31),
    }
}

fn lane(vector: &Vector, size: u32, index: u32) -> u64 {
    let bits = 8 << size;
    let at = index * bits;
    (vector[usize::from(at >= 64)] >> (at % 64)) & (u64::MAX >> (64 - bits))
}

fn add_lane(vector: &mut Vector, size: u32, index: u32, value: u64) {
    let at = index * (8 << size);
    vector[usize::from(at >= 64)] |= value << (at % 64);
}

// Widen with integer operations so FMLA still observes signaling NaNs.
fn widen_half(half: u32, fpcr: u32) -> u64 {
    let sign = (half & 0x8000) << 16;
    let exponent = (half >> 10) & 31;
    let fraction = half & 0x3ff;
    let magnitude = match exponent {
        31 => 0x7f80_0000 | (fraction << 13),
        0 if fraction == 0 || fpcr & FPCR_FZ16 != 0 => 0,
        0 => {
            let top = 31 - fraction.leading_zeros();
            ((top + 103) << 23) | ((fraction << (23 - top)) & 0x7f_ffff)
        }
        _ => ((exponent + 112) << 23) | (fraction << 13),
    };
    u64::from(sign | magnitude)
}

pub fn registers(
    word: u32,
    operands: &mut Operands,
    fpcr: u32,
    run: impl FnOnce(u32, u32, &mut Vector, &Vector, &Vector, u32) -> u32,
) -> u32 {
    let kind = operation(word);
    if kind == Operation::None {
        return 0;
    }
    let q = (word >> 30) & 1;
    let high = (word >> 11) & 1;
    let low = (word >> 21) & 1;
    let widen = matches!(
        kind,
        Operation::WidenMultiply | Operation::WidenMultiplyElement
    );
    let size = if widen { 2 } else { (word >> 22) & 3 };
    let lanes = (8 << q) >> size;
    let mut n = [0; 2];
    let mut m = [0; 2];
    if widen {
        let element = kind == Operation::WidenMultiplyElement;
        let negate = (word >> if element { 14 } else { 23 }) & 1;
        let first = ((word >> 29) & 1) * lanes;
        let index = (high << 2) | (low << 1) | ((word >> 20) & 1);
        for i in 0..lanes {
            let half_n = lane(&operands.vn, 1, first + i) as u32 ^ (negate << 15);
            let half_m = lane(&operands.vm, 1, if element { index } else { first + i });
            add_lane(&mut n, 2, i, widen_half(half_n, fpcr));
            add_lane(&mut m, 2, i, widen_half(half_m as u32, fpcr));
        }
    } else {
        // Rotate Vm by a multiple of 90 degrees. A product broadcasts
        // the real or imaginary part of Vn to both lanes of each pair.
        let rotation = match kind {
            Operation::Multiply => (word >> 11) & 3,
            Operation::MultiplyElement => (word >> 13) & 3,
            _ => ((word >> 11) & 2) | 1,
        };
        let odd = rotation & 1;
        let pair = if size == 1 { (high << 1) | low } else { high };
        for i in 0..lanes {
            let imaginary = i & 1;
            let base = if kind == Operation::MultiplyElement {
                2 * pair
            } else {
                i - imaginary
            };
            let negate = if imaginary != 0 {
                rotation >> 1
            } else {
                odd ^ (rotation >> 1)
            };
            let from = if kind == Operation::Add {
                i
            } else {
                i - imaginary + odd
            };
            let value = lane(&operands.vm, size, base + (imaginary ^ odd));
            add_lane(&mut n, size, i, lane(&operands.vn, size, from));
            add_lane(
                &mut m,
                size,
                i,
                value ^ (u64::from(negate) << ((8 << size) - 1)),
            );
        }
    }
    // Zero inputs and a zero accumulator clear the upper half without flags.
    if q == 0 {
        operands.vd[1] = 0;
    }
    let vector = if kind == Operation::Add {
        VectorOperation::Add
    } else {
        VectorOperation::MultiplyAdd
    };
    let flags = run(
        vector as u32,
        size,
        &mut operands.vd,
        &n,
        &m,
        fpcr & FPCR_ARITHMETIC,
    );
    1 | (flags << 8)
}
