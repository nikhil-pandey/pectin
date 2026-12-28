//! Port of tests/drivers/rtc_host_test.cpp. The C++ suite still checks the native caller.

use crate::battery::{
    BatteryTelemetry, format_battery_summary, format_voltage, is_battery_present, uv_to_mv,
};
use crate::clock::{DEBOUNCE_US, WriteDecision, WriteLimiter, epoch, from_calendar, to_calendar};
use crate::ffi;
use crate::mailbox::*;
use core::ffi::CStr;
use core::mem::MaybeUninit;

mod firmware;

#[test]
fn mailbox_framing() {
    assert_eq!(tag(false), 0x0003_0087);
    assert_eq!(tag(true), 0x0003_8087);
    assert_eq!(
        [
            TIME,
            ALARM,
            ALARM_PENDING,
            ALARM_ENABLE,
            CHARGE,
            CHARGE_MIN,
            CHARGE_MAX,
            BATTERY
        ],
        [0, 1, 2, 3, 4, 5, 6, 7]
    );
    for reg in 0..=7 {
        assert!(valid_register(reg));
    }
    assert!(!valid_register(8));
    assert!(!valid_register(u32::MAX));

    let time = 1_796_842_731;
    assert_eq!(
        request(false, TIME, 0),
        [32, 0, 0x0003_0087, 8, 8, TIME, 0, 0]
    );
    let mut get = [32, 0x8000_0000, 0x0003_0087, 8, 0x8000_0008, TIME, time, 0];
    for length in [8, 4, 0] {
        get[4] = 0x8000_0000 | length;
        assert_eq!(response(false, &get), Some(time));
    }
    get[4] = 0x8000_0008;
    get[6] = 0x9000_0000;
    assert_eq!(response(false, &get), Some(0x9000_0000));
    for (index, value) in [(1, 0x8000_0001), (4, 8), (4, 0), (2, 0x0003_8087), (0, 28)] {
        let mut bad = get;
        bad[index] = value;
        assert_eq!(response(false, &bad), None);
    }

    assert_eq!(
        request(true, TIME, time),
        [32, 0, 0x0003_8087, 8, 8, TIME, time, 0]
    );
    let mut set = [32, 0x8000_0000, 0x0003_8087, 8, 0x8000_0008, TIME, time, 0];
    assert!(response(true, &set).is_some());
    set[4] = 0x8000_0000;
    assert!(response(true, &set).is_some());
    set[4] = 8;
    assert!(response(true, &set).is_none());
    set[4] = 0x8000_0008;
    set[1] = 0x8000_0001;
    assert!(response(true, &set).is_none());
    set[1] = 0x8000_0000;
    set[2] = 0x0003_0087;
    assert!(response(true, &set).is_none());
}

#[test]
#[allow(
    unsafe_code,
    reason = "Only the rtc_policy.hpp boundary accepts null frames and buffers"
)]
fn null_native_arguments() {
    let mut value = MaybeUninit::new(0x9000_0000);
    // SAFETY: Both parsers permit a null frame. GET has a separate writable output word.
    assert!(!unsafe { ffi::pectin_rtc_response(false, None, Some(&mut value)) });
    // SAFETY: SET takes no output word and permits a null frame.
    assert!(!unsafe { ffi::pectin_rtc_response(true, None, None) });
    // SAFETY: The summary adapter accepts a null buffer regardless of the capacity.
    let len = unsafe { ffi::pectin_rtc_summary(present_battery(), core::ptr::null_mut(), 10) };
    assert_eq!(len, 0);
}

#[test]
fn epoch_filtering_and_y2038() {
    for seconds in [0, 11, 86_400, 1_704_067_199, u32::MAX] {
        assert!(epoch(seconds.into(), 0).is_none());
    }
    for seconds in [
        1_704_067_200,
        1_796_842_731,
        0x7fff_ffff,
        0x8000_0000,
        2_500_000_000,
        0xffff_fffe,
    ] {
        assert!(epoch(seconds, 0).is_some());
    }

    // Signed GMT is cast to uint64_t by the native adapter.
    for seconds in [-1_i64, -1_796_842_731, 0, 11, 0xffff_ffff, 0x1_0000_0000] {
        assert!(epoch(seconds as u64, 0).is_none());
    }
    for seconds in [1_796_842_731_i64, 0x8000_0000, 0xffff_fffe] {
        assert_eq!(epoch(seconds as u64, 0), Some(seconds as u32));
    }
    let gmt_2049 = i64::from(2_500_000_000_u32);
    assert_eq!(gmt_2049, 2_500_000_000);
    assert!(gmt_2049 > 0);

    let time = 1_796_842_731u32;
    for (ns, expected) in [
        (0, time),
        (499_999_999, time),
        (500_000_000, time + 1),
        (999_999_999, time + 1),
        (1_000_000_000, time),
    ] {
        assert_eq!(epoch(time.into(), ns), Some(expected));
    }
    assert_eq!(epoch(0x8000_0000, 750_000_000), Some(0x8000_0001));
    assert_eq!(epoch(0xffff_fffe, 500_000_000), None);
    assert_eq!(epoch(0xffff_fffe, 499_999_999), Some(0xffff_fffe));
    assert_eq!(epoch(u64::MAX, 500_000_000), None);
}

fn present_battery() -> BatteryTelemetry {
    BatteryTelemetry {
        bbat_ok: true,
        chg_ok: true,
        bbat_uv: 3_012_400,
        chg_uv: 3_000_000,
        ..Default::default()
    }
}

enum Reading<'a> {
    Voltage(bool, u32),
    Summary(&'a BatteryTelemetry),
}

#[allow(
    unsafe_code,
    reason = "The native log formatters write to MaybeUninit byte slots"
)]
fn format_log<const N: usize>(reading: Reading<'_>, fill: u8) -> (usize, [u8; N]) {
    let mut output = [MaybeUninit::new(fill); N];
    let len = match reading {
        Reading::Voltage(readable, uv) => format_voltage(readable, uv, &mut output),
        Reading::Summary(battery) => format_battery_summary(battery, &mut output),
    };
    // SAFETY: Every slot starts initialized. Both formatters only overwrite slots with bytes.
    (len, output.map(|slot| unsafe { slot.assume_init() }))
}

#[test]
fn battery_telemetry_formatting() {
    for (uv, mv) in [
        (0, 0),
        (499, 0),
        (500, 1),
        (3_012_499, 3012),
        (3_012_500, 3013),
        (u32::MAX, 4_294_967),
    ] {
        assert_eq!(uv_to_mv(uv), mv);
    }

    for (readable, uv, expected) in [
        (false, 3_000_000, c"n/a"),
        (true, 0, c"0mV"),
        (true, 3_012_400, c"3012mV"),
    ] {
        let (_, bytes) = format_log::<64>(Reading::Voltage(readable, uv), b'X');
        assert_eq!(CStr::from_bytes_until_nul(&bytes).unwrap(), expected);
    }
    let present = present_battery();
    let absent = BatteryTelemetry {
        bbat_ok: true,
        chg_ok: true,
        ..Default::default()
    };
    let unavailable = BatteryTelemetry::default();
    for (battery, detected, expected) in [
        (&present, true, c"bbat=3012mV(present) chg=3000mV"),
        (&absent, false, c"bbat=0mV(absent) chg=0mV"),
        (&unavailable, false, c"bbat=n/a chg=n/a"),
    ] {
        assert_eq!(is_battery_present(battery), detected);
        let (_, bytes) = format_log::<64>(Reading::Summary(battery), b'X');
        assert_eq!(CStr::from_bytes_until_nul(&bytes).unwrap(), expected);
    }

    let mut edge = BatteryTelemetry {
        bbat_ok: true,
        bbat_uv: 999_400,
        ..Default::default()
    };
    assert!(!is_battery_present(&edge));
    edge.bbat_uv = 1_000_000;
    assert!(is_battery_present(&edge));

    let (len, tiny) = format_log::<8>(Reading::Summary(&present), b'X');
    assert_eq!(len, 7);
    assert_eq!(tiny[7], 0);
    assert_eq!(&tiny, b"bbat=30\0");
    let (len, one) = format_log::<1>(Reading::Voltage(true, 3_000_000), b'Z');
    assert_eq!(len, 0);
    assert_eq!(one[0], 0);
    assert_eq!(format_battery_summary(&present, &mut []), 0);
}

impl WriteLimiter {
    fn record_write(&mut self, epoch: u32, now: u64) {
        *self = Self {
            has_written: true,
            last_epoch: epoch,
            last_write_us: now,
        };
    }
}

#[test]
fn write_limiter() {
    use WriteDecision::*;
    let mut limiter = WriteLimiter::default();
    for seconds in [0, 11, (-5_i64) as u64, 0xffff_ffff] {
        assert_eq!(limiter.evaluate_utc(seconds, 0, 1_000_000).0, RejectInvalid);
    }
    assert!(!limiter.has_written);
    let t0 = 10_000_000;
    let time = 1_796_842_731;
    assert_eq!(
        limiter.evaluate_utc(time, 200_000_000, t0),
        (Write, 1_796_842_731)
    );

    // Failed hardware writes leave history unchanged, allowing an immediate retry.
    let (decision, target) = limiter.evaluate_utc(time, 200_000_000, t0 + 100_000);
    assert_eq!(decision, Write);
    limiter.record_write(target, t0);
    for (seconds, elapsed) in [
        (time, 200_000),
        (time + 1, 200_000),
        (time + 1, 2_000_000),
        (time + 2, 2_000_000),
        (time + 3, 2_000_000),
    ] {
        assert_eq!(limiter.evaluate_utc(seconds, 0, t0 + elapsed).0, Debounced);
    }
    for seconds in [time + 4, time] {
        assert_eq!(
            limiter.evaluate_utc(seconds, 0, t0 + 2_000_000),
            (Write, seconds as u32)
        );
    }
    let t1 = t0 + DEBOUNCE_US;
    let (decision, target) = limiter.evaluate_utc(time + 5, 0, t1);
    assert_eq!((decision, target), (Write, 1_796_842_736));
    limiter.record_write(target, t1);

    let future = 2_500_000_000;
    let (decision, target) = limiter.evaluate_utc(future, 0, t1 + 100_000);
    assert_eq!((decision, target), (Write, 2_500_000_000));
    limiter.record_write(target, t1 + 100_000);
    assert_eq!(limiter.evaluate_utc(future, 0, t1 + 200_000).0, Debounced);
    assert_eq!(limiter.evaluate_utc(future, 0, t1).0, Debounced);
    assert_eq!(limiter.evaluate_utc(future + 10, 0, t1).0, Write);
    assert_eq!(
        limiter.evaluate_utc(11, 0, t1 + 10_000_000).0,
        RejectInvalid
    );
}

#[test]
fn calendar_offset() {
    let monotonic = 24_658_550_877_227;
    let mac = 1_773_151_932_419_403;
    assert_eq!(from_calendar(1_797_810_483, 296_630_000, monotonic), mac);
    assert_eq!(
        to_calendar(mac, monotonic),
        Some((1_797_810_483, 296_630_000))
    );
    let pi = from_calendar(1_797_810_015, 0, 127_205_230);
    assert_eq!(pi, 1_797_809_887_794_770);
    assert_eq!(
        to_calendar(pi, 127_205_230 + 2_500_000),
        Some((1_797_810_017, 500_000_000))
    );
    assert_eq!(to_calendar(-2, 1), None);
    assert_eq!(to_calendar(-1, 1), Some((0, 0)));
}
