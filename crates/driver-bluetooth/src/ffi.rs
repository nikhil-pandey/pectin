//! UART service registration, kernel methods and private bring-up operations.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed OSData and UART state, and the kernel panic trap"
)]

// On the freestanding ELF target the shared assembly bridge places
// variadic words on the Darwin stack. Hosts use their C convention.
macro_rules! log {
    ($format:expr $(, $argument:expr)* $(,)?) => {{
        #[cfg(target_os = "none")]
        pectin_kernel_iokit::log_words($format, &[$($argument as u64),*]);
        #[cfg(not(target_os = "none"))]
        crate::ffi::uart::kpi_IOLog($format.as_ptr() $(, $argument)*);
    }};
}

mod boot;
mod port;
pub(crate) mod register;
mod uart;

use core::mem::{align_of, offset_of, size_of};

use crate::h4::{ChipReports, H4Commands, H4Data, H4Receive, Publication};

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

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
