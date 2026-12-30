//! C linkage for native/dvfs_policy.hpp. The governor owns all state and buffers.
#![allow(
    unsafe_code,
    reason = "Native clock policy symbols and IORegistry buffers"
)]

use core::ffi::c_char;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::dvfs::reporting::{Readings, Schedule, Summary, TEXT_BYTES};
use crate::dvfs::{self, Load, MAX_CPUS, MAX_LEVELS, OperatingPoint, Params, State, Table};

const _: () = {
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

// SAFETY: Two u32 parameters and the layout-checked result are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_dvfs_params(up: u32, down: u32) -> Params {
    Params::new(up, down)
}

/// # Safety
/// Exclusively lend an initialized table for the duration of the call.
// SAFETY: The driver builds its zero-initialized table before publication.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_build(min: u32, max: u32, table: &mut Table) {
    table.build(min, max);
}

/// # Safety
/// Lend a fully initialized, immutable table for this call.
// SAFETY: The adapter supplies the governor's complete rate table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_nearest(table: &Table, hz: u64) -> u32 {
    table.nearest_index(hz)
}

// SAFETY: The requested and acknowledged frequencies are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_dvfs_accepted(request: u32, actual: u32) -> bool {
    dvfs::ack_accepted(request, actual)
}

// SAFETY: The requested and acknowledged frequencies are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_dvfs_exact(request: u32, actual: u32) -> bool {
    dvfs::ack_exact(request, actual)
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

// The standalone decimal cases in cpu_dvfs_host_test.cpp exercise the same
// writer as format_time. Only the test needs to read back its byte slots.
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
