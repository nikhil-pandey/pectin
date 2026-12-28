//! C linkage for native/h4.hpp. The port lock protects the wire state.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed UART state and the kernel panic trap"
)]

use core::mem::{align_of, offset_of, size_of};

use crate::h4::{ChipReports, H4Commands, H4Data, H4Receive};

#[repr(C)]
pub struct Delivery {
    bytes: *const u8,
    count: u32,
}

const _: () = {
    assert!(size_of::<H4Data>() == 6 && align_of::<H4Data>() == 2);
    assert!(offset_of!(H4Data, remaining) == 0 && offset_of!(H4Data, header) == 2);
    assert!(offset_of!(H4Data, low) == 3 && offset_of!(H4Data, kind) == 4);
    assert!(size_of::<H4Commands>() == 10 && align_of::<H4Commands>() == 2);
    assert!(offset_of!(H4Commands, data) == 0 && offset_of!(H4Commands, header) == 6);
    assert!(offset_of!(H4Commands, remaining) == 7 && offset_of!(H4Commands, opcode) == 8);
    assert!(size_of::<ChipReports>() == 36 && align_of::<ChipReports>() == 4);
    assert!(offset_of!(ChipReports, queries) == 0 && offset_of!(ChipReports, replies) == 4);
    assert!(offset_of!(ChipReports, substituted) == 8 && offset_of!(ChipReports, cancels) == 12);
    assert!(
        offset_of!(ChipReports, cancel_replies) == 16 && offset_of!(ChipReports, withheld) == 20
    );
    assert!(offset_of!(ChipReports, completions_withheld) == 24);
    assert!(
        offset_of!(ChipReports, open_cancels) == 28
            && offset_of!(ChipReports, completion_due) == 32
    );
    assert!(offset_of!(ChipReports, status) == 33 && offset_of!(ChipReports, chip) == 34);
    assert!(offset_of!(ChipReports, length) == 35);
    assert!(size_of::<H4Receive>() == 268 && align_of::<H4Receive>() == 2);
    assert!(offset_of!(H4Receive, data) == 0 && offset_of!(H4Receive, packet) == 6);
    assert!(offset_of!(H4Receive, used) == 264 && offset_of!(H4Receive, passthrough) == 266);
    assert!(size_of::<Delivery>() == 16 && align_of::<Delivery>() == 8);
    assert!(offset_of!(Delivery, bytes) == 0 && offset_of!(Delivery, count) == 8);
};

/// # Safety
/// Lend aligned, initialized command state immutably for this call.
// SAFETY: tx_discard_locked scans a local copy of the wire state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_commands_idle(commands: &H4Commands) -> bool {
    commands.idle()
}

/// # Safety
/// Lend aligned, initialized command state exclusively for this call.
// SAFETY: The worker holds the lock over the live state. Discard advances its own copy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_command(commands: &mut H4Commands, byte: u8) -> u16 {
    commands.command(byte)
}

/// # Safety
/// Lend an aligned, initialized report exclusively for this call.
// SAFETY: The worker updates the zero-initialized report under the port lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_sent(report: &mut ChipReports, opcode: u16) {
    report.sent(opcode);
}

/// # Safety
/// Lend aligned, initialized receive state immutably for this call.
// SAFETY: rx_pump_locked checks the packet boundary under the port lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_receive_idle(receiver: &H4Receive) -> bool {
    receiver.idle()
}

/// # Safety
/// Supply separate, aligned and initialized objects. Lend the receiver and
/// report exclusively and the input byte immutably for this call. Consume any
/// nonempty result synchronously before changing the receiver or byte.
// SAFETY: The locked adapter keeps both the byte and packet alive for the
// writer. No Rust borrow of the service spans that callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_receive(
    receiver: &mut H4Receive,
    byte: &u8,
    report: &mut ChipReports,
) -> Delivery {
    let bytes = receiver.receive(byte, report);
    Delivery {
        bytes: bytes.as_ptr(),
        count: bytes.len() as u32, // At most one 258-byte event.
    }
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
