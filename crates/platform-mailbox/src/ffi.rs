//! Native mailbox interface in native/mailbox.hpp and native/clock_policy.hpp.
#![allow(unsafe_code, reason = "C linkage and caller-owned property buffers")]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::sync::atomic::AtomicBool;

use crate::clock::{self, Range, Rates};
use crate::decoder::{self, Report};
use crate::display::{self, Diagnostic, Framebuffer, Settings};
use crate::property;
use crate::telemetry::{self, Startup, Telemetry};
use pectin_platform_mailbox_channel::{Channel, Sender};

const _: () = {
    assert!(size_of::<AtomicBool>() == 1 && align_of::<AtomicBool>() == 1);
    assert!(size_of::<Startup>() == 32 && align_of::<Startup>() == 4);
    assert!(offset_of!(Startup, arm) == 0 && offset_of!(Startup, measured) == 4);
    assert!(offset_of!(Startup, v3d) == 8 && offset_of!(Startup, core) == 12);
    assert!(offset_of!(Startup, emmc) == 16 && offset_of!(Startup, temperature) == 20);
    assert!(offset_of!(Startup, maximum) == 24 && offset_of!(Startup, throttled) == 28);
    assert!(size_of::<Telemetry>() == 36 && align_of::<Telemetry>() == 4);
    assert!(offset_of!(Telemetry, revision) == 0 && offset_of!(Telemetry, arm) == 4);
    assert!(offset_of!(Telemetry, arm_measured) == 8 && offset_of!(Telemetry, arm_max) == 12);
    assert!(offset_of!(Telemetry, v3d) == 16 && offset_of!(Telemetry, v3d_measured) == 20);
    assert!(offset_of!(Telemetry, v3d_max) == 24 && offset_of!(Telemetry, temperature) == 28);
    assert!(offset_of!(Telemetry, throttled) == 32);
    assert!(size_of::<Report>() == 32 && align_of::<Report>() == 4);
    assert!(offset_of!(Report, clock) == 0 && offset_of!(Report, result) == 4);
    assert!(offset_of!(Report, initial) == 8 && offset_of!(Report, enabled) == 12);
    assert!(offset_of!(Report, last) == 16 && offset_of!(Report, initial_rate) == 20);
    assert!(offset_of!(Report, last_rate) == 24 && offset_of!(Report, measured) == 28);
    assert!(size_of::<Range>() == 8 && align_of::<Range>() == 4);
    assert!(offset_of!(Range, low) == 0 && offset_of!(Range, high) == 4);
    assert!(size_of::<Rates>() == 8 && align_of::<Rates>() == 4);
    assert!(offset_of!(Rates, arm) == 0 && offset_of!(Rates, v3d) == 4);
    assert!(size_of::<Settings>() == 24 && align_of::<Settings>() == 4);
    assert!(offset_of!(Settings, width) == 0 && offset_of!(Settings, height) == 4);
    assert!(offset_of!(Settings, depth) == 8 && offset_of!(Settings, pitch) == 12);
    assert!(
        offset_of!(Settings, virtual_width) == 16 && offset_of!(Settings, virtual_height) == 20
    );
    assert!(size_of::<Framebuffer>() == 32 && align_of::<Framebuffer>() == 8);
    assert!(offset_of!(Framebuffer, address) == 0 && offset_of!(Framebuffer, size) == 8);
    assert!(offset_of!(Framebuffer, width) == 12 && offset_of!(Framebuffer, height) == 16);
    assert!(offset_of!(Framebuffer, virtual_height) == 20);
    assert!(offset_of!(Framebuffer, pitch) == 24 && offset_of!(Framebuffer, depth) == 28);
    assert!(size_of::<Diagnostic>() == 48 && align_of::<Diagnostic>() == 4);
    assert!(offset_of!(Diagnostic, width) == 0 && offset_of!(Diagnostic, height) == 4);
    assert!(offset_of!(Diagnostic, double_buffer) == 8 && offset_of!(Diagnostic, success) == 12);
    assert!(
        offset_of!(Diagnostic, response) == 16 && offset_of!(Diagnostic, physical_status) == 20
    );
    assert!(
        offset_of!(Diagnostic, physical_width) == 24
            && offset_of!(Diagnostic, physical_height) == 28
    );
    assert!(offset_of!(Diagnostic, allocation_status) == 32 && offset_of!(Diagnostic, base) == 36);
    assert!(offset_of!(Diagnostic, size) == 40 && offset_of!(Diagnostic, pitch) == 44);
};

/// # Safety
/// The boot thread lends its initialized, disjoint firmware limits and
/// revision exclusively. Supply a ready, unlocked sender for all reads.
// SAFETY: The board completes this probe before publishing its drivers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_probe(
    sender: Sender<'_>,
    revision: &mut u32,
    arm: &mut Range,
    v3d: &mut Range,
    core_max: &mut u32,
) -> Startup {
    telemetry::probe(&sender, revision, arm, v3d, core_max)
}

/// # Safety
/// Supply a live, unlocked sender. The exclusive output may be uninitialized
/// and must stay disjoint from the channel throughout all six exchanges.
// SAFETY: The native caller lends a separate Telemetry record.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_telemetry(
    sender: Sender<'_>,
    ready: bool,
    revision: u32,
    arm_max: u32,
    v3d_max: u32,
    out: &mut MaybeUninit<Telemetry>,
) {
    out.write(telemetry::snapshot(
        &sender, ready, revision, arm_max, v3d_max,
    ));
}

fn publish(result: Option<u32>, out: Option<&mut MaybeUninit<u32>>) -> bool {
    let Some(value) = result else { return false };
    if let Some(out) = out {
        out.write(value);
    }
    true
}

/// # Safety
/// Lend a synchronous sender under the same conditions as exchange. A
/// non-null output must be exclusively writable and disjoint from it.
// SAFETY: Caller supplies a clock request and an optional output word.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_clock(
    sender: Sender<'_>,
    tag: u32,
    id: u32,
    value: u32,
    skip_turbo: u32,
    out: Option<&mut MaybeUninit<u32>>,
) -> bool {
    publish(clock::request(&sender, tag, id, value, skip_turbo), out)
}

/// # Safety
/// Lend an unlocked sender and a null or separate exclusive output word.
// SAFETY: The native adapter samples the AVS register before entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_temperature(
    sender: Sender<'_>,
    avs: u32,
    out: Option<&mut MaybeUninit<u32>>,
) -> bool {
    publish(telemetry::temperature(&sender, avs), out)
}

/// # Safety
/// Supply an unlocked sender, a live aligned thermal byte accessed only
/// atomically, and two disjoint exclusively writable outputs.
// SAFETY: Only the watchdog owns both outputs and changes the thermal flag.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_thermal_transition(
    sender: Sender<'_>,
    avs: u32,
    thermal: *mut bool,
    temperature: &mut MaybeUninit<u32>,
    hot: &mut MaybeUninit<bool>,
) -> bool {
    // SAFETY: The watchdog publishes this same byte with release stores.
    let current = unsafe { AtomicBool::from_ptr(thermal) };
    let Some((temp, next)) = telemetry::transition(&sender, avs, current) else {
        return false;
    };
    temperature.write(temp);
    hot.write(next);
    true
}

/// # Safety
/// Supply a ready channel after the decoder's exclusive claim. Hold no
/// mailbox lock. The thermal flag must be a live aligned byte accessed
/// atomically. The logger may only read its record until return.
// SAFETY: Sole mailbox.hpp entry for the decoder's boot-time clock request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_decoder_clocks(
    channel: &Channel,
    thermal: *mut bool,
    log: extern "C" fn(&Report),
) -> bool {
    // SAFETY: The watchdog updates this byte with atomic release stores
    // and every reader uses the matching acquire operation.
    let thermal = unsafe { AtomicBool::from_ptr(thermal) };
    decoder::hold(channel, thermal, |report| log(report))
}

/// # Safety
/// Lend a live native channel on this thread. A locked sender requires
/// ownership of its mailbox lock through return. The initialized frame is
/// disjoint from the channel and exclusively writable for count words.
// SAFETY: vc_mailbox.cpp supplies a local frame and a synchronous channel.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_exchange(
    sender: Sender<'_>,
    words: *mut u32,
    count: u32,
) -> bool {
    if words.is_null() || !(4..=1024).contains(&count) {
        return false;
    }
    // SAFETY: The native caller lends the complete aligned frame, bounded above.
    sender.send(unsafe { core::slice::from_raw_parts_mut(words, count as usize) })
}

/// # Safety
/// Supply a synchronous channel under the same lock and lifetime conditions
/// as exchange. The aligned, initialized frame must be exclusively writable
/// for count words within one allocation.
// SAFETY: mailbox.hpp lends the sender and a separate local frame for one exchange.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_single(
    sender: Sender<'_>,
    words: *mut u32,
    count: u32,
    tag: u32,
    request_bytes: u32,
    checked: bool,
) -> bool {
    if words.is_null() || !(7..=1024).contains(&count) {
        return false;
    }
    // SAFETY: The caller guarantees initialized local storage with the checked length.
    let words = unsafe { core::slice::from_raw_parts_mut(words, count as usize) };
    property::single(words, tag, request_bytes, checked, |w| sender.send(w))
}

/// # Safety
/// Lend an unlocked sender for one exchange and a disjoint, exclusively
/// writable settings record. The record may be uninitialized.
// SAFETY: vc_mailbox.cpp supplies the caller's output until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_display_settings(
    sender: Sender<'_>,
    index: u32,
    output: &mut MaybeUninit<Settings>,
) -> bool {
    let Some(settings) = display::settings(&sender, index) else {
        return false;
    };
    output.write(settings);
    true
}

/// # Safety
/// Lend an unlocked sender, six writable address bytes, and optionally
/// a writable status word, all disjoint for the duration of this call.
// SAFETY: The board caller supplies the full address and separate diagnostics.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_board_mac(
    sender: Sender<'_>,
    output: &mut MaybeUninit<[u8; 6]>,
    response: Option<&mut MaybeUninit<u32>>,
) -> bool {
    let (status, address) = property::board_mac(&sender);
    if let Some(response) = response {
        response.write(status);
    }
    let Some(address) = address else {
        return false;
    };
    output.write(address);
    address != [0; 6]
}

/// # Safety
/// Lend a live, unlocked sender for the synchronous exchange.
// SAFETY: Only the board caller supplies a sender. Zero denotes an absent serial.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_board_serial(sender: Sender<'_>) -> u64 {
    property::board_serial(&sender)
}

/// # Safety
/// Lend a live unlocked sender, a readable input of input_len bytes and
/// an exclusively writable output of output_len bytes, each in one allocation.
/// Supply a null or writable status word. All borrows must be disjoint and
/// remain valid through the synchronous call.
// SAFETY: The native adapter checks both pointers and measures its command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_command(
    sender: Sender<'_>,
    input: *const u8,
    input_len: u32,
    output: *mut MaybeUninit<u8>,
    output_len: u32,
    status: Option<&mut MaybeUninit<u32>>,
) -> bool {
    // SAFETY: The caller supplies non-null buffers. The u32 lengths fit
    // isize on the target and neither slice escapes this exchange.
    let (input, output) = unsafe {
        (
            core::slice::from_raw_parts(input, input_len as usize),
            core::slice::from_raw_parts_mut(output, output_len as usize),
        )
    };
    let Some(code) = property::command(&sender, input, output) else {
        return false;
    };
    if let Some(status) = status {
        status.write(code);
    }
    true
}

/// # Safety
/// Supply a sender under the same conditions as single. The aligned
/// output records must be exclusively writable and disjoint from each other
/// and the sender. Neither record needs to contain initialized data.
// SAFETY: mailbox.hpp lends the native output and diagnostics for the negotiation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_framebuffer(
    sender: Sender<'_>,
    width: u32,
    height: u32,
    depth: u32,
    double_buffer: bool,
    output: *mut Framebuffer,
    diagnostic: *mut Diagnostic,
) -> bool {
    let result = display::framebuffer(
        width,
        height,
        depth,
        double_buffer,
        |w| sender.send(w),
        |report| {
            // SAFETY: The caller provides writable storage for every attempt.
            unsafe { diagnostic.write(report) };
        },
    );
    let Some(framebuffer) = result else {
        return false;
    };
    // SAFETY: Write the separate output only after the entire reply checks out.
    unsafe { output.write(framebuffer) };
    true
}

/// # Safety
/// Supply a live synchronous sender as for single and hold the native lock
/// for the entire selection, blank and restore sequence.
// SAFETY: vc_mailbox.cpp uses the locked sender for all three calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_blank(sender: Sender<'_>, index: u32, blank: bool) -> bool {
    display::blank_selected(index, blank, |w| sender.send(w))
}

// SAFETY: Both ranges and the two rate pairs are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_mailbox_requested(
    arm: Range,
    v3d: Range,
    current: Rates,
    mhz: Rates,
    boot: bool,
) -> Rates {
    Rates {
        arm: arm.requested(mhz.arm, current.arm, boot),
        v3d: v3d.requested(mhz.v3d, current.v3d, boot),
    }
}

// SAFETY: Rates and the four flags cross by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_mailbox_rates(
    rates: Rates,
    hot: bool,
    governed: bool,
    arm: bool,
    v3d: bool,
) -> Rates {
    rates.writes(hot, governed, arm, v3d)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: Never unwind through native code. The driver build rejects
    // reachable panic paths. Trap again if execution resumes.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
