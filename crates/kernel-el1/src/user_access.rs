//! 26B131 alignment-fault entry and recoverable user accesses in unaligned.S.
#![allow(
    unsafe_code,
    reason = "XNU alignment-fault ABI and privileged PAN changes"
)]

use crate::context::Context;
use crate::hardware::El1;
use crate::memory::Fault;
use crate::unaligned::{self, Access};
use core::arch::asm;

#[cfg(qemu_emulation)]
use crate::qemu::emulation::{xnu_alignment_fault, xnu_copyin, xnu_user_abort};

// SAFETY: el1.py binds the 26B131 XNU routines.
#[cfg(not(qemu_emulation))]
unsafe extern "C" {
    fn xnu_copyin(user: u64, word: &mut u32, bytes: u64) -> i32;
    fn xnu_alignment_fault(state: *mut Context, result: *mut i32) -> i32;
    fn xnu_user_abort(state: *mut Context, esr: u64, address: u64, status: u32, protection: u32);
}

// SAFETY: unaligned.S reads and writes two consecutive little-endian words,
// clearing the high word on a short read.
unsafe extern "C" {
    fn user_read(address: u64, value: &mut u128, pair: u32) -> u32;
    fn user_swap(address: u64, old: &mut u128, value: &u128, pair: u32) -> u32;
}

impl El1 {
    pub fn copy_instruction(&self, pc: u64) -> Option<u32> {
        let mut word = 0;
        // SAFETY: XNU checks the user address and copies exactly one word
        // into our live stack slot. A failed copy never supplies an opcode.
        let fault = unsafe { xnu_copyin(pc, &mut word, 4) };
        (fault == 0).then_some(word)
    }

    pub fn user_read(&self, access: &Access) -> Option<u128> {
        let mut value = 0;
        let base = access.base();
        let pair = access.pair().into();
        // SAFETY: Access bounds the aligned block to user space. Only the
        // assembly touches user memory. XNU recovers faults with EFAULT and
        // both paths restore PAN before returning the local snapshot.
        let fault = unsafe {
            asm!(".arch_extension pan", "msr pan, #0", options(nostack));
            let fault = user_read(base, &mut value, pair);
            asm!(".arch_extension pan", "msr pan, #1", options(nostack));
            fault
        };
        (fault == 0).then_some(value)
    }

    pub fn user_swap(&self, access: &Access, mut old: u128, value: u128) -> Option<u128> {
        let base = access.base();
        let pair = access.pair().into();
        // SAFETY: The probed user block is aligned for CASAL or CASPAL.
        // The operands are separate, initialized stack values. XNU recovers
        // mapping races through the same fault table before PAN is restored.
        let fault = unsafe {
            asm!(".arch_extension pan", "msr pan, #0", options(nostack));
            let fault = user_swap(base, &mut old, &value, pair);
            asm!(".arch_extension pan", "msr pan, #1", options(nostack));
            fault
        };
        (fault == 0).then_some(old)
    }
}

/// # Safety
/// The 26B131 handler passes an aligned, readable flavor and, for 0x15,
/// a readable CPSR. An AArch64 EL0 fault grants exclusive access to the
/// initialized general registers, PC and NEON header of the full context.
/// Both pointers must satisfy XNU's original alignment handler contract.
/// The calling thread is live at EL1 with PAN set and fault recovery active.
// SAFETY: el1.py redirects XNU's alignment handler call with its original ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn platform_alignment_fault(state: *mut Context, result: *mut i32) -> i32 {
    // SAFETY: Forward the original exception frame and result pointers.
    unsafe { alignment_fault(state, result) }
}

/// # Safety
/// Same frame, result and thread requirements as `platform_alignment_fault`.
#[inline(always)]
pub(crate) unsafe fn alignment_fault(state: *mut Context, result: *mut i32) -> i32 {
    // SAFETY: The flavor and mode checks precede borrowing the complete frame.
    let action = unsafe {
        if (*state).flavor == 0x15 && (*state).cpsr & 0x1f == 0 {
            unaligned::emulate(&El1::enter(), &mut *state)
        } else {
            Err(Fault::Unhandled)
        }
    };
    match action {
        Ok(()) | Err(Fault::RetryFetch) => 0,
        // SAFETY: No Rust borrow survives dispatch. XNU gets the original arguments.
        Err(Fault::Unhandled) => unsafe { xnu_alignment_fault(state, result) },
        Err(Fault::Abort { address, syndrome }) => {
            let protection = if syndrome & (1 << 6) != 0 { 3 } else { 1 };
            // SAFETY: The complete EL0 frame is ours until XNU handles the
            // fault. It returns for a retry if the page can be resolved.
            // Signal delivery on an unrecoverable fault does not return.
            unsafe {
                (*state).abort(address, syndrome);
                xnu_user_abort(state, syndrome.into(), address, syndrome & 63, protection);
            }
            0
        }
    }
}
