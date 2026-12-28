//! C linkage for native/rtc_policy.hpp. No native address survives a call.
#![allow(
    unsafe_code,
    reason = "C linkage, native output buffers and the kernel panic trap"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::battery::{self, BatteryTelemetry};
use crate::clock::{self, Firmware, Sample, Snapshot, WriteDecision, WriteLimiter};
use crate::mailbox::{self, Frame};

const _: () = {
    assert!(size_of::<Frame>() == 32 && align_of::<Frame>() == 4);
    assert!(
        size_of::<Firmware>() == 16
            && align_of::<Firmware>() == 8
            && offset_of!(Firmware, set) == 8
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
    assert!(size_of::<WriteDecision>() == 1);
};

// Keep the host workload's protocol assertions tied to the Rust implementation.
#[cfg(not(target_os = "none"))]
// SAFETY: rtc_rust.hpp reads exactly these twelve immutable u32 values.
#[unsafe(no_mangle)]
pub static pectin_rtc_protocol: [u32; 12] = [
    mailbox::tag(false),
    mailbox::tag(true),
    mailbox::TIME,
    mailbox::ALARM,
    mailbox::ALARM_PENDING,
    mailbox::ALARM_ENABLE,
    mailbox::CHARGE,
    mailbox::CHARGE_MIN,
    mailbox::CHARGE_MAX,
    mailbox::BATTERY,
    clock::MIN_EPOCH,
    clock::DEBOUNCE_US as u32,
];

// SAFETY: Unique RTC symbol taking a register number by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_valid_reg(reg: u32) -> bool {
    mailbox::valid_register(reg)
}

/// # Safety
/// Supply exclusive, aligned space for eight words, initially uninitialized if desired.
// SAFETY: Both native request builders pass a complete local frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_request(
    write: bool,
    reg: u32,
    value: u32,
    out: &mut MaybeUninit<Frame>,
) {
    out.write(mailbox::request(write, reg, value));
}

/// # Safety
/// A non-null frame must contain eight initialized words. A non-null result
/// must be exclusively writable and disjoint from the frame.
// SAFETY: The native parsers supply a response and a separate optional result.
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

/// # Safety
/// The output must be writable exclusively for this call.
// SAFETY: The caller supplies a local result and a copy of the last successful write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_evaluate(
    history: WriteLimiter,
    seconds: u64,
    ns: u32,
    now: u64,
    out: &mut MaybeUninit<u32>,
) -> WriteDecision {
    let (decision, target) = history.evaluate_utc(seconds, ns, now);
    if !matches!(decision, WriteDecision::RejectInvalid) {
        out.write(target);
    }
    decision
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
// SAFETY: Native callers pass the capacity of the log buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_voltage(
    readable: bool,
    uv: u32,
    buf: *mut MaybeUninit<u8>,
    cap: usize,
) -> usize {
    // SAFETY: Borrow only for this formatting call.
    battery::format_voltage(readable, uv, unsafe { output(buf, cap) })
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

// SAFETY: All Firmware arguments contain synchronous, non-throwing callbacks.
// The read callback writes only its supplied word and retains no reference.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_sample(firmware: Firmware) -> Sample {
    firmware.sample()
}

/// # Safety
/// Exclusively lend a zero-initialized snapshot for the duration of the register reads.
// SAFETY: The native adapter supplies a fresh local record. Filling it in place avoids
// the freestanding memcpy implementation, which uses XNU's reserved x18 register.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rtc_inspect(firmware: Firmware, state: &mut Snapshot) {
    firmware.inspect(state)
}

// SAFETY: Same callback contract as sample. Voltage is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_charge(firmware: Firmware, uv: u32) -> bool {
    firmware.charge(uv)
}

// SAFETY: Same callback contract as sample. The clock sample is an initialized copy.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_start(firmware: Firmware, time: Sample) -> u32 {
    firmware.start(time)
}

// SAFETY: Same callback contract as sample. The offset is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rtc_save_start(firmware: Firmware, offset: i64) -> bool {
    firmware.save_start(offset)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
