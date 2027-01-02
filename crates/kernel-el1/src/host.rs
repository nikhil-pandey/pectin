//! Host entry points used by the native Rosetta hook workload.
#![allow(unsafe_code, reason = "C linkage for tests/cpu/rosetta_hook.c")]

use crate::float::{Operands, Vector};
use crate::{arithmetic, float};

// SAFETY: The host archive alone provides this integer-only symbol.
#[unsafe(no_mangle)]
extern "C" fn pectin_flagm_result(word: u32, nzcv: u32, reg: u64, translated: i32) -> u32 {
    arithmetic::flags(word, nzcv, reg, translated != 0).unwrap_or(u32::MAX)
}

// SAFETY: Unique hosted export. rosetta_hook.c checks the X86None discriminant.
#[unsafe(no_mangle)]
extern "C" fn pectin_x86_operation(word: u32) -> u32 {
    float::x86_operation(word).unwrap_or(27)
}

/// # Safety
/// The caller lends an exclusive, initialized three-register snapshot and
/// supplies x86_run from x86_float.S for this call.
// SAFETY: Unique host symbol matching the declaration in rosetta_hook.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_float_registers(
    word: u32,
    operands: &mut Operands,
    fpcr: u32,
    translated: i32,
    run: unsafe extern "C" fn(u32, u32, &mut Vector, u32) -> u32,
) -> u32 {
    float::registers(
        word,
        operands,
        fpcr,
        translated != 0,
        |operation, wide, values, control| {
            // SAFETY: The decoder selects a valid table index and precision.
            // x86_run borrows the initialized pair only for the call.
            unsafe { run(operation, wide, values, control) }
        },
    )
}
