//! C linkage for native/button_policy.hpp. All borrows end before HID dispatch.
#![allow(unsafe_code, reason = "C linkage for the native power button service")]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::button::{self, Edge, HidKeyEvent, Mode, PinFields, PressStats, Samples};

const _: () = {
    assert!(size_of::<Mode>() == 4 && align_of::<Mode>() == 4);
    assert!(size_of::<Edge>() == 1 && align_of::<Edge>() == 1);
    assert!(size_of::<PinFields>() == 16 && align_of::<PinFields>() == 4);
    assert!(offset_of!(PinFields, mux_shift) == 4);
    assert!(offset_of!(PinFields, pull_off) == 8 && offset_of!(PinFields, pull_shift) == 12);
    assert!(size_of::<HidKeyEvent>() == 12 && align_of::<HidKeyEvent>() == 4);
    assert!(offset_of!(HidKeyEvent, usage) == 4 && offset_of!(HidKeyEvent, down) == 8);
    assert!(size_of::<Samples>() == 24 && align_of::<Samples>() == 8);
    assert!(offset_of!(Samples, candidate_since_us) == 8 && offset_of!(Samples, have_sample) == 16);
    assert!(offset_of!(Samples, candidate_pressed) == 17 && offset_of!(Samples, armed) == 18);
    assert!(size_of::<PressStats>() == 24 && align_of::<PressStats>() == 8);
    assert!(
        offset_of!(PressStats, press_start_us) == 8 && offset_of!(PressStats, last_hold_ms) == 16
    );
};

// SAFETY: Unique button symbol taking the bank and register offset by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_gio_reg(bank: u32, reg: u32) -> u32 {
    button::gio_reg(bank, reg)
}

// SAFETY: The native pin description and register word are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_pin_fsel(fields: PinFields, mux: u32) -> u32 {
    fields.fsel(mux)
}

// SAFETY: Same checked PinFields layout as the mux decoder.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_pin_pull(fields: PinFields, pull: u32) -> u32 {
    fields.pull(pull)
}

// SAFETY: The native driver supplies a copy of the GPIO data word.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_level_is_pressed(data: u32) -> bool {
    button::level_is_pressed(data)
}

// SAFETY: The native driver supplies a copy of the direction word.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_line_is_input(iodir: u32) -> bool {
    button::line_is_input(iodir)
}

// SAFETY: Both register values are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_bus_reads_valid(data: u32, iodir: u32) -> bool {
    button::bus_reads_valid(data, iodir)
}

// SAFETY: The HID service supplies scalar event attributes only.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_copy_event_matches(
    event_type: u32,
    has_matching: bool,
    page: u32,
    usage: u32,
) -> bool {
    button::copy_event_matches(event_type, has_matching, page, usage)
}

// SAFETY: The returned keyboard event has the checked native layout.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_power_key_event(down: bool) -> HidKeyEvent {
    button::power_key_event(down)
}

// SAFETY: Scalar boot arguments in, a valid 32-bit Mode out.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_parse_mode(present: bool, value: i32) -> Mode {
    button::parse_mode(present, value)
}

// SAFETY: The native boot argument and limits are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_button_clamp_u32(
    present: bool,
    value: i32,
    default: u32,
    lo: u32,
    hi: u32,
) -> u32 {
    button::clamp_u32(present, value, default, lo, hi)
}

/// # Safety
/// Exclusively lend the initialized sample history for this call.
// SAFETY: The driver resets the history before starting the work loop.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_button_reset(samples: &mut Samples, debounce_us: u64) {
    samples.reset(debounce_us);
}

/// # Safety
/// Exclusively lend initialized samples and, if non-null, a disjoint writable
/// timestamp slot. The reported button level must be passed by value.
// SAFETY: The work loop owns the history and supplies a local timestamp.
// The concurrent HID query only accesses the separate native atomic flag.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_button_step(
    samples: &mut Samples,
    pressed: bool,
    now_us: u64,
    reported_pressed: bool,
    edge_us: Option<&mut MaybeUninit<u64>>,
) -> Edge {
    let edge = samples.step(pressed, now_us, reported_pressed);
    if !matches!(edge, Edge::None)
        && let Some(out) = edge_us
    {
        // Timestamp the first sample of the stable run.
        out.write(samples.candidate_since_us);
    }
    edge
}

/// # Safety
/// Exclusively lend initialized counters and supply a valid Edge discriminant.
// SAFETY: The service work loop records only edges returned by the sampler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_button_on_edge(stats: &mut PressStats, edge: Edge, edge_us: u64) {
    stats.on_edge(edge, edge_us);
}
