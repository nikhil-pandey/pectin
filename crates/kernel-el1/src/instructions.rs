//! Operand snapshots and native instruction helpers shared with the CPU suites.
#![allow(
    unsafe_code,
    reason = "C instruction helpers and native floating-point assembly"
)]

use crate::float::{Operands, Vector};
use crate::hardware::Masked;
use crate::{complex, float};

// SAFETY: el1_bindings.c takes the declared integer widths. x86_float.S
// and complex_float.S use the AArch64 C ABI and 16-byte snapshots. None
// of these helpers retain pointers.
unsafe extern "C" {
    safe fn el1_instruction(word: u32) -> u32;
    fn x86_run(operation: u32, wide: u32, values: &mut Vector, fpcr: u32) -> u32;
    fn vector_run(
        operation: u32,
        size: u32,
        d: &mut Vector,
        n: &Vector,
        m: &Vector,
        fpcr: u32,
    ) -> u32;
    safe fn el1_vector_op(word: u32) -> u32;
    fn el1_sha512_result(op: u32, d: &Vector, n: &Vector, m: &Vector, result: &mut Vector);
    fn el1_lane_result(op: u32, n: u64, m: u64, a: u64, rotate: u32) -> u64;
}

pub fn replacement(word: u32) -> u32 {
    el1_instruction(word)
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

// enum lane_op from lanes.h. Keep the original discriminant private so that
// neither helper can receive an incompatible operation from safe Rust.
pub struct VectorOp(u32);

impl VectorOp {
    pub fn decode(word: u32) -> Option<Self> {
        let op = el1_vector_op(word);
        (1..=8).contains(&op).then_some(Self(op))
    }

    pub fn third_register(&self, word: u32) -> Option<u32> {
        match self.0 {
            1 | 2 => Some(word >> 10), // XorThree or BitClearXor
            3 | 4 => None,
            _ => Some(word), // whole-register operations also read the destination
        }
    }

    pub fn result(self, n: Vector, m: Vector, a: Vector, shift: u32) -> Vector {
        if self.0 >= 5 {
            let mut result = [0; 2];
            // SAFETY: Only whole-register operations reach this helper.
            // The inputs are snapshots and the output is distinct.
            unsafe { el1_sha512_result(self.0, &a, &n, &m, &mut result) };
            return result;
        }
        // SAFETY: lanes.h accepts these four operations and a six-bit rotation.
        core::array::from_fn(|i| unsafe { el1_lane_result(self.0, n[i], m[i], a[i], shift & 63) })
    }
}
