//! Scalar SSE emulation from kernel/translation/x86_float.h at 1c256e0,
//! derived from Cam396's Project Malum. The native FPU performs arithmetic.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

use crate::arithmetic::{self, FPSR_IOC};

pub type Vector = [u64; 2];

#[repr(C)]
pub struct Operands {
    pub vd: Vector,
    pub vn: Vector,
    pub vm: Vector,
}

// fast_path.S saves three Q registers at SP and starts the GPR spill at +48.
const _: () = {
    assert!(size_of::<Operands>() == 48 && align_of::<Operands>() == 8);
    assert!(core::mem::offset_of!(Operands, vn) == 16);
    assert!(core::mem::offset_of!(Operands, vm) == 32);
};

// Indices in x86_float.S, each with single and double precision entries.
const SUB: u32 = 3;
const MIN: u32 = 5;
const UNARY: u32 = 8;
const SQRT: u32 = UNARY + 3;
const TO_SINGLE: u32 = UNARY + 4;
const TO_DOUBLE: u32 = UNARY + 5;
const EQUAL: u32 = 24;
const GREATER_EQUAL: u32 = EQUAL + 1;
const GREATER: u32 = GREATER_EQUAL + 1;

// X86None was the first index outside the original 27-entry operation table.
const _: () = assert!(size_of_val(&GREATER) == 4 && GREATER + 1 == 27);

pub fn x86_operation(word: u32) -> Option<u32> {
    if word & 0xffa0_0c00 == 0x9e20_0800 {
        let opcode = (word >> 12) & 15;
        return (opcode <= MIN).then_some(opcode);
    }
    if word & 0xffa0_7c00 == 0x9e20_4000 {
        let opcode = (word >> 15) & 63;
        let wide = (word >> 22) & 1;
        // Reject reserved unary forms and same-precision conversions.
        if opcode > 15 || (0xdf38 >> opcode) & 1 == 0 || opcode == 4 + wide {
            return None;
        }
        return Some(UNARY + opcode);
    }
    match word & 0xffa0_fc00 {
        0x5ea0_e400 => Some(EQUAL),         // FCMEQ
        0x5e20_ec00 => Some(GREATER_EQUAL), // FCMGE
        0x5ea0_ec00 => Some(GREATER),       // FCMGT
        _ => None,
    }
}

pub fn registers(
    word: u32,
    operands: &mut Operands,
    fpcr: u32,
    translated: bool,
    run: impl FnOnce(u32, u32, &mut Vector, u32) -> u32,
) -> u32 {
    if arithmetic::is_rounding(word) {
        operands.vd = operands.vn;
        return arithmetic::round_registers(word, &mut operands.vd, fpcr);
    }
    if !translated {
        return 0;
    }
    let Some(operation) = x86_operation(word) else {
        return 0;
    };

    let wide = (word >> 22) & 1;
    let (mask, infinity, quiet, sign) = if wide != 0 {
        (u64::MAX, 0x7ff0_0000_0000_0000, 1 << 51, 1 << 63)
    } else {
        (0xffff_ffff, 0x7f80_0000, 1 << 22, 1 << 31)
    };
    let mut values = [operands.vn[0] & mask, operands.vm[0] & mask];
    let nan_n = values[0] & !sign > infinity;
    let nan_m = values[1] & !sign > infinity;
    let flags = if operation <= SUB && (nan_n || nan_m) {
        // x86 quiets the first NaN, but either signaling input raises IOC.
        let signaling = (nan_n && values[0] & quiet == 0) || (nan_m && values[1] & quiet == 0);
        values[0] = (if nan_n { values[0] } else { values[1] }) | quiet;
        u32::from(signaling) * FPSR_IOC
    } else {
        let flags = run(operation, wide, &mut values, fpcr & (3 << 22));
        // An invalid operation produces a negative NaN on x86.
        if (operation <= SUB || operation == SQRT) && !nan_n && values[0] & !sign > infinity {
            values[0] |= sign;
        }
        flags
    };

    // Binary arithmetic preserves the upper part of Vn. Other instructions
    // preserve Vd, and FCVT changes the width of the low part written back.
    if operation <= MIN {
        operands.vd = operands.vn;
    }
    let wide_result = match operation {
        TO_SINGLE => false,
        TO_DOUBLE => true,
        _ => wide != 0,
    };
    operands.vd[0] = if wide_result {
        values[0]
    } else {
        (operands.vd[0] & !0xffff_ffff) | (values[0] & 0xffff_ffff)
    };
    1 | (flags << 8)
}
