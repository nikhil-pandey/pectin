//! C linkage for native/rtc_policy.hpp and the host response fixture. No native address survives a call.
#![allow(
    unsafe_code,
    reason = "C linkage, native output buffers and the kernel panic trap"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::battery::{self, BatteryTelemetry};
use crate::clock::{self, Change, Sample, Snapshot, WriteLimiter};
#[cfg(not(target_os = "none"))]
use crate::mailbox;
use crate::mailbox::{Frame, Mailbox, Reply};

const _: () = {
    assert!(size_of::<Frame>() == 32 && align_of::<Frame>() == 4);
    assert!(
        size_of::<Mailbox>() == 16
            && align_of::<Mailbox>() == 8
            && offset_of!(Mailbox, failure) == 8
    );
    assert!(
        size_of::<Sample>() == 8 && align_of::<Sample>() == 4 && offset_of!(Sample, readable) == 4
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
    assert!(size_of::<Reply>() == 1);
    assert!(
        Reply::Unavailable as u8 == 0 && Reply::Failed as u8 == 1 && Reply::Received as u8 == 2
    );
};

/// # Safety
/// A non-null frame must contain eight initialized words. A non-null result
/// must be exclusively writable and disjoint from the frame.
// SAFETY: The native parsers supply a response and a separate optional result.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_response(
    write: bool,
    frame: Option<&Frame>,
    out: Option<&mut MaybeUninit<u32>>,
) -> bool {
    let Some(value) = frame.and_then(|frame| mailbox::response(write, frame)) else {
        return false;
    };
    if let Some(out) = out {
        out.write(value);
    }
    true
}

// SAFETY: Scalar arguments and result. Zero lies outside the valid epoch range.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_epoch(seconds: u64, ns: u32) -> u32 {
    clock::epoch(seconds, ns).unwrap_or(0)
}

// SAFETY: The calendar and monotonic readings are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_from_calendar(seconds: u64, ns: u32, monotonic: u64) -> i64 {
    clock::from_calendar(seconds, ns, monotonic)
}

/// # Safety
/// Provide two disjoint, exclusively writable output slots.
// SAFETY: The native calendar adapter supplies separate seconds and nanoseconds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_to_calendar(
    offset: i64,
    monotonic: u64,
    seconds: &mut MaybeUninit<u64>,
    ns: &mut MaybeUninit<u32>,
) -> bool {
    let Some((s, n)) = clock::to_calendar(offset, monotonic) else {
        return false;
    };
    seconds.write(s);
    ns.write(n);
    true
}

// SAFETY: Scalar microvolts in and millivolts out.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_uv_to_mv(uv: u32) -> u32 {
    battery::uv_to_mv(uv)
}

// SAFETY: Telemetry is an initialized copy with the layout checked above.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_present(battery: BatteryTelemetry) -> bool {
    battery::is_battery_present(&battery)
}

/// # Safety
/// A non-null buffer must be exclusively writable for cap bytes in a single
/// allocation, with cap no larger than isize::MAX.
unsafe fn output<'a>(buf: *mut MaybeUninit<u8>, cap: usize) -> &'a mut [MaybeUninit<u8>] {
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
pub unsafe extern "C" fn pectin_rtc_summary(
    battery: BatteryTelemetry,
    buf: *mut MaybeUninit<u8>,
    cap: usize,
) -> usize {
    // SAFETY: Borrow only for this formatting call.
    battery::format_battery_summary(&battery, unsafe { output(buf, cap) })
}

// SAFETY: All Mailbox arguments contain synchronous, non-throwing callbacks.
// The sender borrows exactly eight words. The failure logger receives only
// an immutable view after send returns. Neither callback retains the frame.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_sample(mailbox: Mailbox) -> Sample {
    mailbox.sample()
}

/// # Safety
/// Exclusively lend a zero-initialized snapshot for the duration of the register reads.
// SAFETY: The native adapter supplies a fresh local record. Filling it in place avoids
// the freestanding memcpy implementation, which uses XNU's reserved x18 register.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_inspect(mailbox: Mailbox, state: &mut Snapshot) {
    mailbox.inspect(state)
}

// SAFETY: Same callback contract as sample. Voltage is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_charge(mailbox: Mailbox, uv: u32) -> bool {
    mailbox.charge(uv)
}

// SAFETY: Same callback contract as sample. The clock sample is an initialized copy.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_start(mailbox: Mailbox, time: Sample) -> u32 {
    mailbox.start(time)
}

// SAFETY: Same callback contract as sample. The offset is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_save_start(mailbox: Mailbox, offset: i64) -> bool {
    mailbox.save_start(offset)
}

/// # Safety
/// Supply disjoint, initialized history and output under the clock lock. Neither
/// callback may access those slots or reenter the clock during the exchange.
// SAFETY: The native service serializes updates and passes a separate local epoch.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_update(
    mailbox: Mailbox,
    history: &mut WriteLimiter,
    seconds: u64,
    ns: u32,
    now: u64,
    written: &mut u32,
) -> Change {
    mailbox.update(history, seconds, ns, now, written)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
