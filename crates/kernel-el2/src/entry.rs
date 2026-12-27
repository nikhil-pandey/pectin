//! The four callbacks in kernel/shim/cpu.S. The assembly owns each CPU's
//! exception stack, saves general registers and restores the frame on return.

#![allow(
    unsafe_code,
    reason = "EL2 assembly entry points and exception frame ABI"
)]

use crate::resident;
use core::mem::{align_of, offset_of, size_of};

// An EL2 invocation on this CPU. Only the assembly entry points construct one.
pub struct Cpu(());

#[repr(C)]
pub struct TrapFrame {
    pub x: [u64; 31],
    pub elr: u64,
    spsr: u64,
}

// kernel/shim/frame.h allocates the frame rounded up to a 16-byte stack boundary.
const _: () = {
    assert!(offset_of!(TrapFrame, x) == 0);
    assert!(offset_of!(TrapFrame, elr) == 248);
    assert!(offset_of!(TrapFrame, spsr) == 256);
    assert!(size_of::<TrapFrame>() == 264 && align_of::<TrapFrame>() == 8);
    assert!(size_of::<TrapFrame>().next_multiple_of(16) == 272);
};

/// # Safety
/// The primary must enter at EL2 once after installing the vectors and clearing
/// the resident state. Stage 1 supplies the physical map and console selection.
// SAFETY: cpu.S passes the selected PL011 base in x0 with the primary stack set.
#[unsafe(no_mangle)]
unsafe extern "C" fn el2_main(port: usize) -> ! {
    resident::primary(&Cpu(()), port)
}

/// # Safety
/// Firmware or PSCI must enter at EL2 with this CPU's own stack and vectors.
// SAFETY: The shared secondary entry in cpu.S passes the logical CPU in x0.
#[unsafe(no_mangle)]
unsafe extern "C" fn el2_secondary_main(cpu: u64) -> ! {
    resident::secondary(&Cpu(()), cpu)
}

/// # Safety
/// Enter on the EL2 exception stack with a fully initialized, aligned frame.
/// The vector must grant exclusive access until the handler returns.
// SAFETY: cpu.S slot 8 saves the frame at sp and passes it to this unique callback.
#[unsafe(no_mangle)]
unsafe extern "C" fn el2_handle_sync(frame: &mut TrapFrame) {
    resident::handle_sync(&Cpu(()), frame);
}

/// # Safety
/// Enter at EL2 with a fully initialized, aligned frame that remains readable
/// and unchanged while this CPU parks.
// SAFETY: cpu.S saves the same frame before calling this unique fatal vector.
#[unsafe(no_mangle)]
unsafe extern "C" fn el2_handle_unhandled(frame: &TrapFrame) -> ! {
    resident::unhandled(&Cpu(()), frame)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // This image has no panic runtime. Never unwind through the vectors.
    Cpu(()).park()
}
