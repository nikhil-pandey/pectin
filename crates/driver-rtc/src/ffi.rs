//! Layout evidence and the kernel panic trap.
#![allow(
    unsafe_code,
    reason = "original buffer fixture and freestanding panic trap"
)]

#[cfg(test)]
use core::mem::MaybeUninit;
use core::mem::{align_of, offset_of, size_of};

use crate::battery::{BatteryReport, BatteryTelemetry};
use crate::clock::{Change, Origin, Sample, Snapshot, StoreResult, WriteLimiter};
use crate::mailbox::Frame;

const _: () = {
    assert!(size_of::<Frame>() == 32 && align_of::<Frame>() == 4);
    assert!(
        size_of::<Sample>() == 8 && align_of::<Sample>() == 4 && offset_of!(Sample, readable) == 4
    );
    assert!(offset_of!(Sample, valid) == 5);
    assert!(size_of::<BatteryReport>() == 24 && align_of::<BatteryReport>() == 8);
    assert!(offset_of!(BatteryReport, length) == 0 && offset_of!(BatteryReport, battery_mv) == 8);
    assert!(offset_of!(BatteryReport, charge_mv) == 12 && offset_of!(BatteryReport, present) == 16);
    assert!(size_of::<Origin>() == 16 && align_of::<Origin>() == 8);
    assert!(offset_of!(Origin, base_usecs) == 0 && offset_of!(Origin, start) == 8);
    assert!(size_of::<StoreResult>() == 8 && align_of::<StoreResult>() == 4);
    assert!(offset_of!(StoreResult, written) == 0 && offset_of!(StoreResult, change) == 4);
    assert!(
        offset_of!(StoreResult, warn_unsaved) == 5 && offset_of!(StoreResult, warn_invalid) == 6
    );
    assert!(size_of::<BatteryTelemetry>() == 20 && align_of::<BatteryTelemetry>() == 4);
    assert!(
        offset_of!(BatteryTelemetry, bbat_uv) == 4
            && offset_of!(BatteryTelemetry, chg_max_uv) == 16
    );
    assert!(size_of::<Snapshot>() == 36 && align_of::<Snapshot>() == 4);
    assert!(offset_of!(Snapshot, battery) == 8 && offset_of!(Snapshot, alarm_known) == 28);
    assert!(offset_of!(Snapshot, alarm) == 32);
    assert!(size_of::<WriteLimiter>() == 16 && align_of::<WriteLimiter>() == 8);
    assert!(
        offset_of!(WriteLimiter, last_epoch) == 4 && offset_of!(WriteLimiter, last_write_us) == 8
    );
    assert!(size_of::<Change>() == 1);
};

/// # Safety
/// A non-null buffer must be exclusively writable for cap bytes in a single
/// allocation throughout the returned borrow, with cap no larger than isize::MAX.
#[cfg(test)]
pub(crate) unsafe fn output<'a>(
    buf: *mut MaybeUninit<u8>,
    cap: usize,
) -> &'a mut [MaybeUninit<u8>] {
    if buf.is_null() {
        return &mut [];
    }
    // SAFETY: The caller provides the range above. Its contents need no initialization.
    unsafe { core::slice::from_raw_parts_mut(buf, cap) }
}

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
