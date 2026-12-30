//! C linkage for native/rtc_policy.hpp. No native address survives a call.
#![allow(
    unsafe_code,
    reason = "C linkage, native output buffers and the kernel panic trap"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::battery::{self, BatteryTelemetry};
use crate::clock::{
    Adjustment, Calendar, Change, Clock, Origin, Sample, Snapshot, StoreResult, WriteLimiter,
};
use crate::mailbox::{Frame, Reply, Transport};
use pectin_platform_mailbox_channel::Channel;

// Each RTC request acquires the native mailbox lock through the shared
// Rust channel. The diagnostic runs after the channel releases that lock.
#[repr(C)]
pub struct Mailbox<'a> {
    channel: &'a Channel,
    failure: extern "C" fn(bool, u32, u32, bool, &Frame),
}

impl Transport for Mailbox<'_> {
    fn send(&mut self, frame: &mut Frame) -> Reply {
        self.channel.exchange(frame)
    }

    fn failure(&mut self, write: bool, reg: u32, value: u32, received: bool, frame: &Frame) {
        (self.failure)(write, reg, value, received, frame);
    }
}

#[repr(C)]
pub struct BatteryReport {
    length: usize,
    battery_mv: u32,
    charge_mv: u32,
    present: bool,
}

#[repr(C)]
pub struct Operations {
    monotonic: extern "C" fn() -> u64,
    now: extern "C" fn() -> u64,
    publish: extern "C" fn(u32),
}

const _: () = {
    assert!(size_of::<Frame>() == 32 && align_of::<Frame>() == 4);
    assert!(
        size_of::<Mailbox<'_>>() == 16
            && align_of::<Mailbox<'_>>() == 8
            && offset_of!(Mailbox<'_>, failure) == 8
    );
    assert!(
        size_of::<Sample>() == 8 && align_of::<Sample>() == 4 && offset_of!(Sample, readable) == 4
    );
    assert!(offset_of!(Sample, valid) == 5);
    assert!(size_of::<BatteryReport>() == 24 && align_of::<BatteryReport>() == 8);
    assert!(offset_of!(BatteryReport, length) == 0 && offset_of!(BatteryReport, battery_mv) == 8);
    assert!(offset_of!(BatteryReport, charge_mv) == 12 && offset_of!(BatteryReport, present) == 16);
    assert!(size_of::<Operations>() == 24 && align_of::<Operations>() == 8);
    assert!(offset_of!(Operations, monotonic) == 0 && offset_of!(Operations, now) == 8);
    assert!(offset_of!(Operations, publish) == 16);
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

/// # Safety
/// Supply a null buffer or exclusive storage for cap bytes as required by output.
// SAFETY: The caller passes a telemetry copy and a separate log buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_report(
    battery: BatteryTelemetry,
    buf: *mut MaybeUninit<u8>,
    cap: usize,
) -> BatteryReport {
    BatteryReport {
        // SAFETY: Borrow only for this formatting call.
        length: battery::format_battery_summary(&battery, unsafe { output(buf, cap) }),
        battery_mv: battery::uv_to_mv(battery.bbat_uv),
        charge_mv: battery::uv_to_mv(battery.chg_uv),
        present: battery::is_battery_present(&battery),
    }
}

/// # Safety
/// Lend a live channel from a thread that can acquire the mailbox lock.
/// All callbacks must return synchronously without unwinding, reentering
/// the mailbox or retaining the frame.
// SAFETY: The adapter supplies the shared channel and its failure logger.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_sample(mut mailbox: Mailbox<'_>) -> Sample {
    mailbox.sample()
}

/// # Safety
/// Meet the sample contract and exclusively lend a zero-initialized snapshot
/// for the duration of the register reads.
// SAFETY: The native adapter supplies a fresh local record. Filling it in place avoids
// the freestanding memcpy implementation, which uses XNU's reserved x18 register.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_inspect(mut mailbox: Mailbox<'_>, state: &mut Snapshot) {
    mailbox.inspect(state)
}

/// # Safety
/// Meet the same mailbox and callback contract as sample.
// SAFETY: The native adapter supplies the same channel and voltage by value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_charge(mut mailbox: Mailbox<'_>, uv: u32) -> bool {
    mailbox.charge(uv)
}

/// # Safety
/// Meet the sample contract and lend the initialized calendar exclusively
/// while holding the clock lock.
/// The sample must come from the same clock. No callback may reenter it.
// SAFETY: Called after taking the native continuous-time origin.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_begin(
    mut mailbox: Mailbox<'_>,
    calendar: &mut Calendar,
    time: Sample,
    current: u64,
) -> Origin {
    calendar.begin(&mut mailbox, time, current)
}

/// # Safety
/// Meet the sample contract and exclusively lend an initialized calendar
/// under the clock lock. If supplied,
/// the new offset is a disjoint, readable local value. All callbacks complete
/// synchronously, cannot throw and may neither access nor reenter the calendar.
// SAFETY: The native service holds the lock through publication and start storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_store(
    mut mailbox: Mailbox<'_>,
    calendar: &mut Calendar,
    seconds: u64,
    ns: u32,
    offset: Option<&i64>,
    ops: Operations,
) -> StoreResult {
    let adjustment = match offset {
        Some(value) => Adjustment::Offset(*value),
        None => Adjustment::Time(seconds, ns),
    };
    calendar.store(
        &mut mailbox,
        adjustment,
        || (ops.monotonic)(),
        || (ops.now)(),
        |written| (ops.publish)(written),
    )
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
