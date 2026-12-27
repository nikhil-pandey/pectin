//! The CPU suites and EL1 share the instruction helpers in kernel/translation.
#![allow(
    unsafe_code,
    reason = "C linkage to the header-only instruction helpers"
)]

use crate::context::Vector;
use crate::hardware::Masked;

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

// SAFETY: el1_bindings.c uses these exact integer widths and the float_operands
// layout checked above. Header functions retain no pointers.
unsafe extern "C" {
    safe fn el1_instruction(word: u32) -> u32;
    safe fn el1_is_float(word: u32, translated: i32) -> i32;
    fn el1_float(word: u32, operands: &mut Operands, fpcr: u32, translated: i32) -> u32;
    safe fn el1_complex_vm(word: u32) -> u32;
    fn el1_complex_float(word: u32, operands: &mut Operands, fpcr: u32) -> u32;
    safe fn el1_flags(word: u32, nzcv: u32, reg: u64, translated: i32) -> u32;
    safe fn el1_vector_op(word: u32) -> u32;
    fn el1_sha512_result(op: u32, d: &Vector, n: &Vector, m: &Vector, result: &mut Vector);
    fn el1_lane_result(op: u32, n: u64, m: u64, a: u64, rotate: u32) -> u64;
}

pub fn replacement(word: u32) -> u32 {
    el1_instruction(word)
}

pub fn is_float(word: u32, translated: bool) -> bool {
    el1_is_float(word, translated.into()) != 0
}

pub fn complex_vm(word: u32) -> Option<u32> {
    let vm = el1_complex_vm(word);
    (vm < 32).then_some(vm)
}

impl Masked {
    pub fn complex_float(&self, word: u32, operands: &mut Operands, fpcr: u32) -> u32 {
        // SAFETY: complex_float.h validates the instruction and works on
        // exclusive snapshots. complex_float.S saves the live FP state while
        // the caller holds IRQ and FIQ masked around the vector operation.
        unsafe { el1_complex_float(word, operands, fpcr) }
    }

    pub fn float(&self, word: u32, operands: &mut Operands, fpcr: u32, translated: bool) -> u32 {
        // SAFETY: EL1 owns all three initialized operands. x86_float.S saves
        // and restores live FP state while the caller has IRQ and FIQ masked.
        unsafe { el1_float(word, operands, fpcr, translated.into()) }
    }
}

pub fn flags(word: u32, nzcv: u32, reg: u64, translated: bool) -> Option<u32> {
    let result = el1_flags(word, nzcv, reg, translated.into());
    (result != u32::MAX).then_some(result)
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
