//! Operand snapshots for native floating-point assembly.
#![allow(unsafe_code, reason = "native floating-point assembly")]

use crate::float::{Operands, Vector};
use crate::hardware::Masked;
use crate::{complex, float};

// SAFETY: x86_float.S and complex_float.S use the AArch64 C ABI and
// 16-byte snapshots. Neither helper retains pointers.
unsafe extern "C" {
    fn x86_run(operation: u32, wide: u32, values: &mut Vector, fpcr: u32) -> u32;
    fn vector_run(
        operation: u32,
        size: u32,
        d: &mut Vector,
        n: &Vector,
        m: &Vector,
        fpcr: u32,
    ) -> u32;
}

impl Masked {
    pub fn complex_float(&self, word: u32, operands: &mut Operands, fpcr: u32) -> u32 {
        complex::registers(word, operands, fpcr, |operation, size, d, n, m, control| {
            // SAFETY: Only FMLA (0) and FADD (1) with size 1..=3 reach the
            // assembly table. The three snapshots are distinct. IRQ and FIQ
            // remain masked while vector_run saves and restores live FP state.
            unsafe { vector_run(operation, size, d, n, m, control) }
        })
    }

    pub fn float(&self, word: u32, operands: &mut Operands, fpcr: u32, translated: bool) -> u32 {
        float::registers(
            word,
            operands,
            fpcr,
            translated,
            |operation, wide, values, control| {
                // SAFETY: x86_operation selects an existing table entry, wide
                // is one bit and values holds two initialized words. x86_run
                // preserves FP state while the caller holds IRQ and FIQ masked.
                unsafe { x86_run(operation, wide, values, control) }
            },
        )
    }
}
