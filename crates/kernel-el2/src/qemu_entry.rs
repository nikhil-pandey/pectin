//! Mock synchronous handler for the primary and secondary entry workload.
//! The test links this callback with kernel/shim/cpu.S and tests/cpu/entry.S.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use core::mem::offset_of;

// Independent view of the slot-8 save area from tests/cpu/handlers.c.
#[repr(C)]
struct Frame {
    x: [u64; 31],
    elr: u64,
    spsr: u64,
}

const _: () = {
    assert!(offset_of!(Frame, elr) == 248);
    assert!(offset_of!(Frame, spsr) == 256);
    assert!(size_of::<Frame>().next_multiple_of(16) == 272);
};

fn check(frame: &mut Frame) {
    if frame.spsr != 0x3c9 {
        return;
    }
    for (i, slot) in frame.x.iter_mut().enumerate() {
        if *slot != i as u64 + 100 {
            return;
        }
        *slot = i as u64 + 8;
    }
    // Skip the failure branch only after checking all 31 GPRs.
    frame.elr = frame.elr.wrapping_add(4);
}

#[allow(
    unsafe_code,
    reason = "EL2 assembly callback and freestanding panic trap"
)]
mod vectors {
    use super::{Frame, check};

    /// # Safety
    /// cpu.S lends its complete, initialized exception frame until return.
    // SAFETY: The mock owns this symbol only in the entry workload.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn el2_handle_sync(frame: *mut Frame) {
        if frame.addr().is_multiple_of(16) {
            // SAFETY: The frame is aligned, exclusively held and live throughout check.
            unsafe { check(&mut *frame) }
        }
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
        // SAFETY: The freestanding fixture cannot unwind through a vector.
        unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
    }
}
