//! Host entry points for the original CPU service, arithmetic and Rosetta workloads.
#![allow(
    unsafe_code,
    reason = "C linkage for the host CPU workloads in tests/cpu"
)]

use crate::{arithmetic, irq};

// SAFETY: The host archive provides this integer-only symbol for platform.c.
#[unsafe(no_mangle)]
extern "C" fn pectin_claim_locally(attached: i32, hint: u32) -> i32 {
    i32::from(irq::claim_locally(attached != 0, hint))
}

// SAFETY: Unique hosted symbol. platform.c checks the integer discriminants.
#[unsafe(no_mangle)]
extern "C" fn pectin_owner_of(attached: i32, token: u32) -> u32 {
    irq::owner_of(attached != 0, token) as u32
}

// SAFETY: Unique hosted symbol matching the uint64_t declaration in platform.c.
#[unsafe(no_mangle)]
extern "C" fn pectin_extend_load(value: u64, width: u32, operation: u32) -> u64 {
    arithmetic::extend_load(value, width, operation)
}

// SAFETY: The host archive alone provides this integer-only symbol.
#[unsafe(no_mangle)]
extern "C" fn pectin_flagm_result(word: u32, nzcv: u32, reg: u64, translated: i32) -> u32 {
    arithmetic::flags(word, nzcv, reg, translated != 0).unwrap_or(u32::MAX)
}

// SAFETY: Unique host export with the int result expected by arithmetic.c.
#[unsafe(no_mangle)]
extern "C" fn pectin_is_rounding(word: u32) -> i32 {
    i32::from(arithmetic::is_rounding(word))
}

/// # Safety
/// The caller lends exclusive access to two initialized, aligned uint64_t
/// words for the duration of the call.
// SAFETY: The host workload passes the two halves of its private V0 snapshot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_round_registers(word: u32, value: &mut [u64; 2], fpcr: u32) -> u32 {
    arithmetic::round_registers(word, value, fpcr)
}
