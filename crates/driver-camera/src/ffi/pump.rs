//! Synchronous UVC pump operations. The native adapter never lends the slot
//! itself or a USB request, and no Rust borrow survives a lock transition.

use super::{Controller, Framer, RawFrame, Stats, plane};
use crate::image::Adjustments;
use crate::uvc::pump::{self, Changes, Frame, Next, Stream};
use core::mem::offset_of;
use core::slice;

#[repr(C)]
pub(super) struct Capture {
    pub(super) data: *const u8,
    pub(super) sequence: u64,
    pub(super) stride: u32,
    pub(super) width: u32,
    pub(super) height: u32,
}

const _: () = {
    assert!(size_of::<Stream>() == 16 && align_of::<Stream>() == 4);
    assert!(offset_of!(Stream, width) == 0 && offset_of!(Stream, height) == 4);
    assert!(offset_of!(Stream, frame_bytes) == 8 && offset_of!(Stream, half) == 12);
    assert!(offset_of!(Stream, start_capture) == 13);
    assert!(size_of::<Next>() == 4 && size_of::<pump::Conversion>() == 4);
    assert!(size_of::<Frame>() == 24 && align_of::<Frame>() == 8);
    assert!(offset_of!(Frame, deadline_us) == 0 && offset_of!(Frame, width) == 8);
    assert!(offset_of!(Frame, height) == 12 && offset_of!(Frame, conversion) == 16);
    assert!(size_of::<Capture>() == 32 && align_of::<Capture>() == 8);
    assert!(offset_of!(Capture, data) == 0 && offset_of!(Capture, sequence) == 8);
    assert!(offset_of!(Capture, stride) == 16 && offset_of!(Capture, width) == 20);
    assert!(offset_of!(Capture, height) == 24);
    assert!(size_of::<Changes>() == 12 && align_of::<Changes>() == 4);
    assert!(offset_of!(Changes, exposure) == 0 && offset_of!(Changes, gain) == 4);
    assert!(offset_of!(Changes, set_exposure) == 8 && offset_of!(Changes, set_gain) == 9);
};

/// # Safety
/// Lend the initialized framer, controller and both counters exclusively
/// and disjointly before publishing the slot or while holding its lock.
// SAFETY: The caller retains all four fields and acts on the copied format.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_start_stream(
    index: u8,
    ready: bool,
    streaming: bool,
    framer: &mut Framer,
    controller: &mut Controller,
    sequence: &mut u64,
    last_us: &mut u64,
) -> Stream {
    pump::prepare(
        index, ready, streaming, framer, controller, sequence, last_us,
    )
}

/// # Safety
/// Lend an initialized framer under the slot lock until return.
// SAFETY: The pump reads the pending count and framer under the same lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_next(framer: &Framer, stop: bool, pending: u32) -> Next {
    framer.next(stop, pending)
}

/// # Safety
/// Supply synchronous, non-throwing XNU uptime and sleep functions. Call
/// without the slot lock, on the dedicated pump thread which may sleep.
// SAFETY: The adapter copies the active settings before releasing its lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_plan(
    width: u32,
    height: u32,
    half: bool,
    streaming: bool,
    last_us: u64,
    now: unsafe extern "C" fn() -> u64,
    sleep: unsafe extern "C" fn(u32),
) -> Frame {
    Frame::plan(
        width,
        height,
        half,
        streaming,
        last_us,
        // SAFETY: The supplied clock has no context and returns uptime in microseconds.
        || unsafe { now() },
        // SAFETY: The pump can sleep here and the delay is in milliseconds.
        |ms| unsafe { sleep(ms) },
    )
}

/// # Safety
/// Lend the initialized plan and capture and separate exclusive statistics.
/// For a non-null capture, keep stride * height bytes of completed RAW10 mapped
/// and readable after the frame-end barrier. Supply a separate, initialized,
/// exclusive YUY2 allocation of at least plan.width * plan.height * 2 bytes.
// SAFETY: The pump owns the YUY2 allocation across the unlocked conversion.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_convert(
    plan: &Frame,
    capture: &Capture,
    previous: u64,
    output: *mut u8,
    red: u32,
    blue: u32,
    brightness: i32,
    stats: &mut Stats,
) -> bool {
    let adjust = Adjustments {
        red,
        blue,
        brightness,
    };
    // SAFETY: The caller lends the completed input and exclusive output as above.
    unsafe { convert(plan, capture, previous, output, adjust, stats) }
}

/// # Safety
/// Keep a non-null capture readable for stride * height bytes and lend
/// plan.width * plan.height * 2 initialized bytes exclusively at output.
/// These must be separate allocations, disjoint from all other arguments.
pub(super) unsafe fn convert(
    plan: &Frame,
    capture: &Capture,
    previous: u64,
    mut output: *mut u8,
    adjust: Adjustments,
    stats: &mut Stats,
) -> bool {
    *stats = Stats::default();
    if !plan.accepts(capture.width, capture.height, capture.sequence, previous) {
        return false;
    }
    // SAFETY: The native owner keeps the completed mapping readable until return.
    let Some(raw) =
        (unsafe { RawFrame::new(&capture.data, capture.stride, capture.width, capture.height) })
    else {
        return false;
    };
    let Some(pitch) = plan.width.checked_mul(2) else {
        return false;
    };
    // SAFETY: Conversion exclusively owns the selected YUY2 rows.
    let Some(dst) = (unsafe { plane(&mut output, pitch, plan.height, pitch as usize) }) else {
        return false;
    };
    plan.convert(&raw, capture.width as usize, dst, adjust, stats)
}

/// # Safety
/// Supply the initialized plan and statistics, and disjoint, exclusively
/// lent controller and counters under the slot lock. For failed conversion,
/// lend the plan's initialized YUY2 allocation exclusively as for convert.
// SAFETY: The adapter reacquires the lock and uses the live controller.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_publish(
    plan: &Frame,
    controller: &mut Controller,
    stats: &Stats,
    sequence: u64,
    last_sequence: &mut u64,
    fallback: &mut u32,
    converted: bool,
    mut output: *mut u8,
) -> Changes {
    let bars = if converted {
        None
    } else {
        let Some(pitch) = plan.width.checked_mul(2) else {
            return Changes::default();
        };
        // SAFETY: The pump still owns these initialized rows under its lock.
        let Some(dst) = (unsafe { plane(&mut output, pitch, plan.height, pitch as usize) }) else {
            return Changes::default();
        };
        Some(dst.data)
    };
    plan.publish(controller, stats, sequence, last_sequence, fallback, bars)
}

/// # Safety
/// Under the slot lock, lend disjoint initialized storage. The frame must be
/// readable for the active byte count (a full frame when zero). The framer,
/// done flag and the smaller of scratch capacity and request size are exclusive.
// SAFETY: The pump owns both allocations and samples the two clocks in order.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_bulk(
    framer: &mut Framer,
    frame: *const u8,
    active: u32,
    output: *mut u8,
    capacity: u32,
    requested: u32,
    clock_us: u64,
    sof_us: u64,
    done: &mut bool,
) -> u32 {
    *done = false;
    let size = pump::frame_bytes(active);
    let cap = capacity.min(requested);
    if frame.is_null() || output.is_null() || cap <= 12 {
        return 0;
    }
    // SAFETY: The caller supplies a live, fully initialized YUY2 frame.
    let frame = unsafe { slice::from_raw_parts(frame, size as usize) };
    // SAFETY: Scratch storage is separate and exclusively lent through return.
    let output = unsafe { slice::from_raw_parts_mut(output, cap as usize) };
    let (clock, sof) = pump::packet_clock(clock_us, sof_us);
    let (written, eof) = framer.bulk(frame, output, clock, sof);
    *done = eof;
    written
}
