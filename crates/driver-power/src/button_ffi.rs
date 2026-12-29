//! C linkage for native/button_policy.hpp. All borrows end before HID dispatch.
#![allow(unsafe_code, reason = "C linkage for the native power button service")]

use core::mem::{align_of, offset_of, size_of};

use crate::button::{
    self, Edge, HidKeyEvent, Line, Mode, Pin, PinFields, Poll, PressStats, Samples, Timing,
};

const _: () = {
    assert!(size_of::<Mode>() == 4 && align_of::<Mode>() == 4);
    assert!(size_of::<Edge>() == 1 && align_of::<Edge>() == 1);
    assert!(size_of::<PinFields>() == 16 && align_of::<PinFields>() == 4);
    assert!(offset_of!(PinFields, mux_shift) == 4);
    assert!(offset_of!(PinFields, pull_off) == 8 && offset_of!(PinFields, pull_shift) == 12);
    assert!(size_of::<HidKeyEvent>() == 12 && align_of::<HidKeyEvent>() == 4);
    assert!(offset_of!(HidKeyEvent, usage) == 4 && offset_of!(HidKeyEvent, down) == 8);
    assert!(offset_of!(HidKeyEvent, send) == 9);
    assert!(size_of::<Pin>() == 8 && align_of::<Pin>() == 4 && offset_of!(Pin, pull) == 4);
    assert!(size_of::<Line>() == 3 && align_of::<Line>() == 1);
    assert!(offset_of!(Line, input) == 1 && offset_of!(Line, pressed) == 2);
    assert!(
        size_of::<Timing>() == 8 && align_of::<Timing>() == 4 && offset_of!(Timing, poll_ms) == 4
    );
    assert!(size_of::<Poll>() == 24 && align_of::<Poll>() == 8);
    assert!(offset_of!(Poll, edge_us) == 0 && offset_of!(Poll, key) == 8);
    assert!(offset_of!(Poll, edge) == 20 && offset_of!(Poll, just_armed) == 21);
    assert!(offset_of!(Poll, pending) == 22);
    assert!(size_of::<Samples>() == 24 && align_of::<Samples>() == 8);
    assert!(offset_of!(Samples, candidate_since_us) == 8 && offset_of!(Samples, have_sample) == 16);
    assert!(offset_of!(Samples, candidate_pressed) == 17 && offset_of!(Samples, armed) == 18);
    assert!(size_of::<PressStats>() == 24 && align_of::<PressStats>() == 8);
    assert!(
        offset_of!(PressStats, press_start_us) == 8 && offset_of!(PressStats, last_hold_ms) == 16
    );
};

// SAFETY: Both pin register values and the board layout are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_pin(fields: PinFields, mux: u32, pull: u32) -> Pin {
    fields.decode(mux, pull)
}

// SAFETY: The service copies both bank-zero registers before startup.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_line(data: u32, iodir: u32) -> Line {
    button::line(data, iodir)
}

// SAFETY: The HID query supplies only scalar attributes and an atomic snapshot.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_copy_event(
    event_type: u32,
    has_matching: bool,
    page: u32,
    usage: u32,
    reported: bool,
) -> HidKeyEvent {
    button::copy_event(event_type, has_matching, page, usage, reported)
}

// SAFETY: Scalar boot arguments in, a valid 32-bit Mode out.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_parse_mode(present: bool, value: i32) -> Mode {
    button::parse_mode(present, value)
}

/// # Safety
/// Exclusively lend the initialized history before starting the work loop.
// SAFETY: Both settings come from the native boot argument reader.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_button_configure(
    samples: &mut Samples,
    has_debounce: bool,
    debounce: i32,
    has_poll: bool,
    poll: i32,
) -> Timing {
    samples.configure(has_debounce, debounce, has_poll, poll)
}

/// # Safety
/// Lend disjoint, initialized history and counters exclusively. The service
/// reads the reported state atomically and supplies a valid mode by value.
// SAFETY: The work loop owns both objects until the new edge is published.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_button_poll(
    samples: &mut Samples,
    stats: &mut PressStats,
    data: u32,
    now_us: u64,
    reported: bool,
    mode: Mode,
) -> Poll {
    samples.poll(stats, data, now_us, reported, mode)
}
