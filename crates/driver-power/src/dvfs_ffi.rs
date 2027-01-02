//! C linkage for native/dvfs_policy.hpp. The governor owns all state and buffers.
#![allow(
    unsafe_code,
    reason = "Native clock policy symbols and IORegistry buffers"
)]

use core::ffi::c_char;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::dvfs::reporting::{Readings, Schedule, Summary, TEXT_BYTES};
use crate::dvfs::{
    self, ArmReply, Load, MAX_CPUS, MAX_LEVELS, OperatingPoint, Options, Params, Startup, State,
    Status, Table, V3dCheck,
};

const _: () = {
    assert!(size_of::<Options>() == 40 && align_of::<Options>() == 4);
    assert!(offset_of!(Options, on) == 0 && offset_of!(Options, sample_ms) == 4);
    assert!(offset_of!(Options, up_percent) == 8 && offset_of!(Options, down_factor) == 12);
    assert!(offset_of!(Options, pmic_s) == 16 && offset_of!(Options, min_hz) == 20);
    assert!(offset_of!(Options, max_hz) == 24 && offset_of!(Options, current_hz) == 28);
    assert!(offset_of!(Options, tick_hz) == 32 && offset_of!(Options, cpus) == 36);
    assert!(size_of::<Status>() == 4);
    assert!(size_of::<Startup>() == 48 && align_of::<Startup>() == 8);
    assert!(offset_of!(Startup, tick_ns) == 0 && offset_of!(Startup, params) == 8);
    assert!(offset_of!(Startup, state) == 20 && offset_of!(Startup, cpus) == 28);
    assert!(offset_of!(Startup, sample_ms) == 32 && offset_of!(Startup, pmic_s) == 36);
    assert!(offset_of!(Startup, status) == 40);
    assert!(size_of::<ArmReply>() == 24 && align_of::<ArmReply>() == 8);
    assert!(offset_of!(ArmReply, failures) == 0 && offset_of!(ArmReply, consecutive) == 8);
    assert!(offset_of!(ArmReply, index) == 12 && offset_of!(ArmReply, changed) == 16);
    assert!(offset_of!(ArmReply, accepted) == 17 && offset_of!(ArmReply, log_failure) == 18);
    assert!(size_of::<V3dCheck>() == 3 && align_of::<V3dCheck>() == 1);
    assert!(offset_of!(V3dCheck, exact) == 0 && offset_of!(V3dCheck, restore) == 1);
    assert!(offset_of!(V3dCheck, satisfied) == 2);
    assert!(size_of::<Schedule>() == 40 && align_of::<Schedule>() == 8);
    assert!(offset_of!(Schedule, period_ns) == 0 && offset_of!(Schedule, next_pmic) == 8);
    assert!(offset_of!(Schedule, next_publish) == 16 && offset_of!(Schedule, next_summary) == 24);
    assert!(offset_of!(Schedule, sleep_ms) == 32 && offset_of!(Schedule, sample_rails) == 36);
    assert!(offset_of!(Schedule, publish) == 37 && offset_of!(Schedule, summarize) == 38);
    assert!(size_of::<Readings>() == 32 && align_of::<Readings>() == 8);
    assert!(offset_of!(Readings, core_uv) == 0 && offset_of!(Readings, core_ua) == 8);
    assert!(offset_of!(Readings, arm_hz) == 16 && offset_of!(Readings, measured_hz) == 20);
    assert!(offset_of!(Readings, milli_c) == 24 && offset_of!(Readings, paired) == 28);
    assert!(size_of::<Summary>() == 56 && align_of::<Summary>() == 8);
    assert!(offset_of!(Summary, average) == 0 && offset_of!(Summary, average_tenth) == 8);
    assert!(offset_of!(Summary, core_uv) == 16 && offset_of!(Summary, core_ua) == 24);
    assert!(offset_of!(Summary, arm_mhz) == 32 && offset_of!(Summary, measured_mhz) == 36);
    assert!(offset_of!(Summary, peak) == 40 && offset_of!(Summary, peak_tenth) == 44);
    assert!(offset_of!(Summary, degrees) == 48 && offset_of!(Summary, degree_tenth) == 52);
    assert!(size_of::<Table>() == 132 && align_of::<Table>() == 4 && offset_of!(Table, hz) == 4);
    assert!(size_of::<Params>() == 12 && align_of::<Params>() == 4);
    assert!(offset_of!(Params, down_factor) == 4 && offset_of!(Params, target_permille) == 8);
    assert!(
        size_of::<State>() == 8 && align_of::<State>() == 4 && offset_of!(State, rate_mult) == 4
    );
    assert!(size_of::<OperatingPoint>() == 8 && align_of::<OperatingPoint>() == 4);
    assert!(offset_of!(OperatingPoint, sram_mv) == 4);
    assert!(size_of::<Load>() == 64 && align_of::<Load>() == 8);
    assert!(offset_of!(Load, prev_idle) == 0 && offset_of!(Load, prev_sample_ns) == 32);
    assert!(offset_of!(Load, weighted) == 40 && offset_of!(Load, ms) == 48);
    assert!(offset_of!(Load, peak) == 56);
};

// SAFETY: The initial schedule and all clock readings cross by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_dvfs_reporting(
    now: u64,
    period_s: u32,
    enabled: bool,
    sample_ms: u32,
    multiplier: u32,
) -> Schedule {
    Schedule::start(now, period_s, enabled, sample_ms, multiplier)
}

/// # Safety
/// Exclusively lend the schedule returned by pectin_dvfs_reporting.
// SAFETY: The governor thread owns the initialized local schedule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_tick(
    schedule: &mut Schedule,
    now: u64,
    enabled: bool,
    sample_ms: u32,
    multiplier: u32,
) {
    schedule.tick(now, enabled, sample_ms, multiplier);
}

/// # Safety
/// Supply disjoint, initialized counters, table and readings. Exclusively
/// lend the load window and full text buffer. The logger must return
/// synchronously without reentry or unwinding and may only read the
/// supplied summary and terminated text through return.
// SAFETY: The native governor thread owns the reporting window and buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_summary(
    table: &Table,
    load: &mut Load,
    times: &[u64; MAX_LEVELS],
    readings: &Readings,
    text: &mut [MaybeUninit<u8>; TEXT_BYTES],
    log: unsafe extern "C" fn(&Summary, *const c_char),
) {
    load.summarize(table, times, readings, text, |summary, text| {
        // SAFETY: Table::format_time initializes through the terminator in
        // this nonempty buffer. The logger retains neither borrow.
        unsafe { log(summary, text.as_ptr().cast()) }
    });
}

/// # Safety
/// Exclusively lend the initialized table until the configuration is returned.
// SAFETY: The driver builds its zero-initialized table before publication.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_start(table: &mut Table, options: Options) -> Startup {
    table.start(options)
}

/// # Safety
/// Lend a fully initialized, immutable table for this call.
// SAFETY: The adapter supplies the governor's complete rate table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_nearest(table: &Table, hz: u64) -> u32 {
    table.nearest_index(hz)
}

/// # Safety
/// Lend the complete, immutable rate table for this call.
// SAFETY: Only the fixed table is borrowed. The native thread owns publication.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_arm_reply(
    table: &Table,
    request: u32,
    actual: u32,
    previous: u32,
    failures: u64,
    consecutive: u32,
) -> ArmReply {
    table.arm_reply(request, actual, previous, failures, consecutive)
}

// SAFETY: The rates and the layout-checked decision are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_dvfs_check_v3d(target: u32, current: u32) -> V3dCheck {
    dvfs::check_v3d(target, current)
}

/// # Safety
/// Exclusively lend the initialized load history and a separate, immutable
/// array of eight initialized idle counters for this call.
// SAFETY: The governor thread owns the history and fills a local snapshot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_sample(
    load: &mut Load,
    now_ns: u64,
    tick_ns: u64,
    idle: &[u32; MAX_CPUS],
    valid: u32,
    cpu_count: u32,
) -> u32 {
    load.sample(now_ns, tick_ns, idle, valid, cpu_count)
}

/// # Safety
/// Supply disjoint, initialized, exclusively writable counters and timestamp.
// SAFETY: Both belong to the single governor thread and neither borrow escapes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_account(
    times: &mut [u64; MAX_LEVELS],
    previous_ns: &mut u64,
    level: u32,
    count: u32,
    now_ns: u64,
) {
    dvfs::account_time(times, previous_ns, level, count, now_ns);
}

/// # Safety
/// Lend an initialized immutable table and a separate initialized state
/// exclusively writable by the governor thread for this call.
// SAFETY: The thread passes its state and the fixed boot table. No mailbox call is made here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_evaluate(
    table: &Table,
    params: Params,
    state: &mut State,
    busiest: u32,
    cap: u32,
) -> u32 {
    table.evaluate(params, state, busiest, cap)
}

/// # Safety
/// Supply an immutable initialized table and exclusive disjoint storage for 32 points.
// SAFETY: The native CPU reporter passes its full local array before constructing OSData.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_encode(
    table: &Table,
    points: &mut [MaybeUninit<OperatingPoint>; MAX_LEVELS],
) -> bool {
    table.encode(points)
}

/// # Safety
/// A non-null pointer must be exclusively writable for cap bytes within
/// one allocation for the returned lifetime. All supported hosts are 64-bit.
unsafe fn output<'a>(buf: *mut MaybeUninit<u8>, cap: u32) -> &'a mut [MaybeUninit<u8>] {
    if buf.is_null() {
        return &mut [];
    }
    // SAFETY: The byte range is supplied by the caller and may be uninitialized.
    unsafe { core::slice::from_raw_parts_mut(buf, cap as usize) }
}

/// # Safety
/// The table and optional array of 32 times must remain initialized and
/// immutable. Provide separate output storage satisfying output() for this call.
// SAFETY: The native driver supplies its fixed time counters and a dedicated log buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_format(
    table: &Table,
    times: Option<&[u64; MAX_LEVELS]>,
    buf: *mut MaybeUninit<u8>,
    cap: u32,
) -> u32 {
    // SAFETY: The exclusive byte borrow ends before the native caller reads the text.
    let out = unsafe { output(buf, cap) };
    table.format_time(times.map_or(&[][..], |values| values.as_slice()), out)
}

// Registry bytes and bounded text outputs from cpu_dvfs_host_test.cpp at
// 93653ac9. Exercise the same caller-owned buffers as the native publishers.
#[test]
fn operating_points() {
    use crate::tests::{mhz, pi5_table};

    let mut levels = pi5_table();
    let mut points = [const { MaybeUninit::<OperatingPoint>::zeroed() }; MAX_LEVELS];
    assert!(levels.encode(&mut points));
    for (i, slot) in points.iter().take(levels.count as usize).enumerate() {
        // SAFETY: The slots start zeroed and encode writes complete u32 fields.
        let point = unsafe { slot.assume_init_ref() };
        assert_eq!(point.hz, mhz(1500 + 100 * i as u32));
        assert_eq!(point.sram_mv, 0);
    }
    // SAFETY: The two initialized u32 fields occupy all eight bytes, with
    // no padding. Check the native bytes copied to OSData, including bit 31.
    let bytes = unsafe { points[9].as_ptr().cast::<[u8; 8]>().read() };
    assert_eq!(bytes, [0, 0x18, 0x0d, 0x8f, 0, 0, 0, 0]);

    let mut reduced = pi5_table();
    reduced.collapse_to_endpoints();
    assert_eq!(levels.nearest_index(reduced.hz[1].into()), 9);
    assert!(reduced.encode(&mut points));
    // SAFETY: The second slot remains initialized across both calls.
    assert_eq!(unsafe { points[1].assume_init_ref() }.hz, mhz(2400));
    levels.hz[2] = levels.hz[1];
    assert!(!levels.encode(&mut points));
    levels.build(0, mhz(2400));
    assert!(!levels.encode(&mut points));
    levels.count = MAX_LEVELS as u32 + 1;
    assert!(!levels.encode(&mut points));
}

#[test]
fn residency_text() {
    use core::ffi::CStr;

    let table = crate::tests::pi5_table();
    let mut times = [0; MAX_LEVELS];
    times[0] = 123_456_789_012;
    times[9] = 50_000_000;
    let mut output = [MaybeUninit::new(b'x'); 256];
    table.format_time(&times, &mut output);
    // SAFETY: Every byte starts initialized and the formatter stores only bytes.
    let bytes = output.map(|slot| unsafe { slot.assume_init() });
    let text = CStr::from_bytes_until_nul(&bytes)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(text.starts_with("1500:123.4 1600:0.0 "));
    assert!(text.contains(" 2400:0.0"));

    for cap in 1..40 {
        let mut small = [MaybeUninit::new(b'x'); 40];
        // SAFETY: The complete table and counters are disjoint from the
        // exclusive output array. Each cap leaves at least one guard byte.
        let n =
            unsafe { pectin_dvfs_format(&table, Some(&times), small.as_mut_ptr(), cap) } as usize;
        let cap = cap as usize;
        assert!(n < cap);
        // SAFETY: Every byte including the untouched guard starts initialized.
        let bytes = small.map(|slot| unsafe { slot.assume_init() });
        assert_eq!(bytes[n], 0);
        assert_eq!(
            CStr::from_bytes_until_nul(&bytes).unwrap().to_bytes().len(),
            n
        );
        assert!(bytes[cap..].iter().all(|&byte| byte == b'x'));
    }
}

#[test]
fn append_decimal() {
    let mut output = [MaybeUninit::new(b'x'); 8];
    for (value, expected) in [(0, c"0"), (u64::MAX, c"1844674")] {
        let len = dvfs::append_dec(&mut output, 0, value) as usize;
        assert_eq!(len, expected.to_bytes().len());
        // SAFETY: Every byte starts initialized and the writer only stores bytes.
        let bytes = output.map(|slot| unsafe { slot.assume_init() });
        assert_eq!(&bytes[..=len], expected.to_bytes_with_nul());
    }
}
