//! Host adapters for the existing CPU service workload.

#![allow(unsafe_code, reason = "C test entry points for tests/cpu/platform.c")]

use crate::firmware::{self, PowerCall};
use core::mem::{align_of, offset_of, size_of};

// struct power_call and enum action from kernel/shim/power.h.
#[repr(C)]
struct Call {
    action: u32,
    value: u64,
}

const _: () = {
    assert!(size_of::<Call>() == 16 && align_of::<Call>() == 8);
    assert!(offset_of!(Call, value) == 8);
};

// SAFETY: The hosted archive is the sole provider of these C test symbols.
// Arguments are scalars and Call matches the C return convention.
#[unsafe(no_mangle)]
extern "C" fn pectin_power_request(function: u64, argument: u64, count: u32) -> Call {
    let (action, value) = match firmware::power_request(function, argument, count) {
        PowerCall::Reply(value) => (0, value),
        PowerCall::Wake(cpu) => (1, u64::from(cpu)),
        PowerCall::PowerDown(function) => (2, function as u64),
        PowerCall::Unknown => (3, u64::MAX),
    };
    Call { action, value }
}

// SAFETY: Unique hosted export matching the uint64_t prototype in platform.c.
#[unsafe(no_mangle)]
extern "C" fn pectin_wake_result(status: u64) -> u64 {
    firmware::wake_result(status)
}

/// # Safety
/// The caller must lend exclusive access to an aligned, initialized uint16_t for this call.
// SAFETY: The unique hosted export matches the pointer and int result in platform.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_should_report(seen: &mut u16) -> i32 {
    i32::from(firmware::should_report(seen))
}
