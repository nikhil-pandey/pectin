//! C linkage for native/dvfs_policy.hpp. The governor owns all state and buffers.
#![allow(
    unsafe_code,
    reason = "Native clock policy symbols and IORegistry buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::dvfs::{self, Load, MAX_CPUS, MAX_LEVELS, OperatingPoint, Params, State, Table};

const _: () = {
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

/// # Safety
/// Lend a fully initialized, immutable table for this call.
#[cfg(not(target_os = "none"))]
// SAFETY: The fixture passes its local table and ceiling.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_cap(table: &Table, cap: u32) -> u32 {
    table.cap_index(cap)
}

/// # Safety
/// Exclusively lend an initialized table for this call.
#[cfg(not(target_os = "none"))]
// SAFETY: The fixture passes its local copy for reduction.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_collapse(table: &mut Table) {
    table.collapse_to_endpoints();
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

// SAFETY: Counter samples and durations are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_dvfs_load(previous: u32, now: u32, tick_ns: u64, elapsed_ns: u64) -> u32 {
    dvfs::load_permille(previous, now, tick_ns, elapsed_ns)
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

/// # Safety
/// Provide exclusive storage satisfying output() for this call.
#[cfg(not(target_os = "none"))]
// SAFETY: The fixture passes a local byte buffer and its capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_dvfs_append(
    buf: *mut MaybeUninit<u8>,
    cap: u32,
    pos: u32,
    value: u64,
) -> u32 {
    // SAFETY: Only the supplied bytes are used during this call.
    dvfs::append_dec(unsafe { output(buf, cap) }, pos, value)
}
