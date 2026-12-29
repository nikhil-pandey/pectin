//! C linkage for firmware upload and native/h4.hpp. The port lock protects the wire state.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed OSData and UART state, and the kernel panic trap"
)]

use core::mem::{align_of, offset_of, size_of};

use crate::h4::{
    self, BlueToolCommand, ChipReports, CommandReply, H4Commands, H4Data, H4Receive, Publication,
};
use crate::hcd::{self, Record};

#[repr(C)]
pub struct BaudPayload {
    bytes: [u8; 6],
}

#[repr(C)]
pub struct Delivery {
    bytes: *const u8,
    count: u32,
}

#[repr(C)]
pub struct BlueToolPacket {
    bytes: *const u8,
    count: u32,
    answered: u16,
}

const _: () = {
    assert!(size_of::<Record>() == 4 && align_of::<Record>() == 2);
    assert!(offset_of!(Record, opcode) == 0 && offset_of!(Record, length) == 2);
    assert!(offset_of!(Record, truncated) == 3);
    assert!(size_of::<CommandReply>() == 1 && align_of::<CommandReply>() == 1);
    assert!(CommandReply::Ignore as u8 == 0 && CommandReply::Success as u8 == 1);
    assert!(CommandReply::Failure as u8 == 2);
    assert!(size_of::<BaudPayload>() == 6 && align_of::<BaudPayload>() == 1);
    assert!(offset_of!(BaudPayload, bytes) == 0);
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
    assert!(size_of::<BlueToolPacket>() == 16 && align_of::<BlueToolPacket>() == 8);
    assert!(offset_of!(BlueToolPacket, bytes) == 0 && offset_of!(BlueToolPacket, count) == 8);
    assert!(offset_of!(BlueToolPacket, answered) == 12);
    assert!(size_of::<Publication>() == 1 && align_of::<Publication>() == 1);
    assert!(Publication::Unchanged as u8 == 0 && Publication::Counters as u8 == 1);
    assert!(Publication::WithChip as u8 == 2);
};

/// # Safety
/// Lend exactly 24 initialized property bytes immutably for this call.
// SAFETY: The radio adapter checks the pointer and exact length while map_hcd
// retains the OSData. No mapped firmware bytes are passed here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_hcd_descriptor(
    data: &[u8; 24],
    address: u32,
    size: u32,
    crc32: u32,
) -> bool {
    hcd::valid_descriptor(data, address, size, crc32)
}

/// # Safety
/// Lend three initialized header bytes immutably for this call.
// SAFETY: upload_cyw43455_firmware copies the whole header into a local array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_hcd_record(header: &[u8; 3], remaining: u32) -> Record {
    hcd::record(header, remaining)
}

/// # Safety
/// Supply a non-null pointer to a single buffer with at least `length` initialized
/// bytes, readable and unchanged for the call.
// SAFETY: native/h4.hpp declares this entry point for hci_cmd_sync.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_command_reply(
    opcode: u16,
    event: u8,
    parameters: *const u8,
    length: u8,
) -> CommandReply {
    // SAFETY: hci_cmd_sync fills exactly this prefix of its 256-byte local
    // buffer before calling. The buffer is live even for a zero-length event.
    let parameters = unsafe { core::slice::from_raw_parts(parameters, usize::from(length)) };
    h4::command_reply(opcode, event, parameters)
}

// SAFETY: native/h4.hpp declares this symbol with a by-value six-byte result.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_bluetooth_baud_payload(baud: u32) -> BaudPayload {
    BaudPayload {
        bytes: h4::baud_payload(baud),
    }
}

/// # Safety
/// Lend the 32 initialized bytes of the process name immutably for this call.
// SAFETY: bt_acquire_port clears the local name buffer before kpi_proc_selfname.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_is_bluetool(process: &[u8; 32]) -> bool {
    h4::is_bluetool(process)
}

/// # Safety
/// Supply separate, initialized and aligned packet storage and byte count
/// exclusively. Consume the result before changing or reusing the storage.
// SAFETY: handle_bluetool_tx_locked holds the port lock over the zero-initialized
// command state and consumes the returned bytes before appending the next byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_bluetool_command(
    packet: &mut [u8; 264],
    used: &mut u32,
    byte: u8,
) -> BlueToolPacket {
    let (bytes, answered) = match h4::bluetool_command(packet, used, byte) {
        BlueToolCommand::Pending => (&[][..], 0),
        BlueToolCommand::Forward(command) => (command, 0),
        BlueToolCommand::Answer(opcode, reply) => (reply, opcode),
    };
    BlueToolPacket {
        bytes: bytes.as_ptr(),
        count: bytes.len() as u32,
        answered,
    }
}

/// # Safety
/// Lend aligned, initialized report snapshots immutably for this call.
// SAFETY: bt_io_worker copies both snapshots under the lock and compares
// the copies after unlocking. Neither pointer refers to live driver state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_publication(
    before: &ChipReports,
    report: &ChipReports,
) -> Publication {
    report.publication(before)
}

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
