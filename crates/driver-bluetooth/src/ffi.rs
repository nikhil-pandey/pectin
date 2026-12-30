//! C linkage for firmware upload and native/h4.hpp. The port lock protects the wire state.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed OSData and UART state, and the kernel panic trap"
)]

mod boot;
mod port;

use core::mem::{align_of, offset_of, size_of};

use crate::h4::{self, ChipReports, H4Commands, H4Data, H4Receive, Publication};
use crate::hcd;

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
/// Lend the 32 initialized bytes of the process name immutably for this call.
// SAFETY: bt_acquire_port clears the local name buffer before kpi_proc_selfname.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_bluetooth_is_bluetool(process: &[u8; 32]) -> bool {
    h4::is_bluetool(process)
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

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
