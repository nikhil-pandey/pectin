//! Host entry points for the original CPU service, arithmetic and Rosetta workloads.
#![allow(
    unsafe_code,
    reason = "C linkage for the host CPU workloads in tests/cpu"
)]

use crate::float::{Operands, Vector};
use crate::{arithmetic, complex, float, irq, scalar};
use core::ffi::c_void;
use core::ptr;
use pectin_kernel_a76::Space;

// SAFETY: Unique hosted symbol. platform.c supplies a uint32_t and an int
// indicating whether to use the kernel image rules.
#[unsafe(no_mangle)]
extern "C" fn pectin_a76_instruction(word: u32, kernel_image: i32) -> u32 {
    let space = if kernel_image != 0 {
        Space::KernelImage
    } else {
        Space::Application
    };
    space.instruction(word)
}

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

/// # Safety
/// platform.c lends an initialized exclusive word and a live pages context.
/// On success the callback supplies a distinct readable or writable span
/// through the end of the 4 KiB page, preserving the address's alignment.
// SAFETY: Hosted equivalent of scalar_access and resolve_byte in scalar.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scalar_access(
    context: *mut c_void,
    resolve: unsafe extern "C" fn(*mut c_void, u64, i32, *mut *mut u8) -> i32,
    address: u64,
    width: u32,
    store: i32,
    value: &mut u64,
) -> i32 {
    if !matches!(width, 1 | 2 | 4 | 8) {
        return 1;
    }
    let result = scalar::access(
        address,
        width,
        store != 0,
        value,
        |address| {
            let mut span = ptr::null_mut();
            // SAFETY: The callback borrows the context and output slot
            // synchronously. Only a successful call provides a usable span.
            let status = unsafe { resolve(context, address, store, &mut span) };
            if status == 0 { Ok(span) } else { Err(status) }
        },
        |span, offset, bytes, word| {
            let pointer = span.wrapping_add(offset as usize);
            // SAFETY: Both fixture pages are aligned and live. Each transfer
            // stays within its resolved page and has natural alignment.
            unsafe {
                match (store != 0, bytes) {
                    (true, 1) => pointer.write_volatile(*word as u8),
                    (true, 2) => pointer.cast::<u16>().write_volatile(*word as u16),
                    (true, 4) => pointer.cast::<u32>().write_volatile(*word as u32),
                    (true, _) => pointer.cast::<u64>().write_volatile(*word),
                    (false, 1) => *word = pointer.read_volatile().into(),
                    (false, 2) => *word = pointer.cast::<u16>().read_volatile().into(),
                    (false, 4) => *word = pointer.cast::<u32>().read_volatile().into(),
                    (false, _) => *word = pointer.cast::<u64>().read_volatile(),
                }
            }
        },
    );
    result.err().unwrap_or(0)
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

// SAFETY: Unique hosted export. x86_host.h checks the X86None discriminant.
#[unsafe(no_mangle)]
extern "C" fn pectin_x86_operation(word: u32) -> u32 {
    float::x86_operation(word).unwrap_or(27)
}

/// # Safety
/// The caller lends an exclusive, initialized three-register snapshot and
/// supplies x86_run from x86_float.S for this call.
// SAFETY: Unique host symbol matching the declaration in x86_host.h.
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

// SAFETY: Unique hosted export matching enum complex_operation in complex_float.c.
#[unsafe(no_mangle)]
extern "C" fn pectin_complex_operation(word: u32) -> complex::Operation {
    complex::operation(word)
}

/// # Safety
/// The caller lends an exclusive, initialized three-register snapshot and
/// supplies vector_run from complex_float.S for this call.
// SAFETY: Unique host symbol matching the declaration in complex_float.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_complex_float(
    word: u32,
    operands: &mut Operands,
    fpcr: u32,
    run: unsafe extern "C" fn(u32, u32, &mut Vector, &Vector, &Vector, u32) -> u32,
) -> u32 {
    complex::registers(word, operands, fpcr, |operation, size, d, n, m, control| {
        // SAFETY: vector_run accepts the decoded FADD or FMLA and size
        // 1..=3. All three initialized snapshots are distinct and live.
        unsafe { run(operation, size, d, n, m, control) }
    })
}
