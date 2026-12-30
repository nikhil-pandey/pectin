//! Native mailbox interface in native/mailbox.hpp and native/clock_policy.hpp.
#![allow(unsafe_code, reason = "C linkage and caller-owned property buffers")]

use core::mem::{align_of, offset_of, size_of};
use core::sync::atomic::AtomicBool;

use crate::clock::{Range, Rates};
use crate::decoder::{self, Report};
use crate::display::{self, Diagnostic, Framebuffer};
use crate::property;
use pectin_platform_mailbox_channel::{Channel, Sender};

const _: () = {
    assert!(size_of::<AtomicBool>() == 1 && align_of::<AtomicBool>() == 1);
    assert!(size_of::<Report>() == 32 && align_of::<Report>() == 4);
    assert!(offset_of!(Report, clock) == 0 && offset_of!(Report, result) == 4);
    assert!(offset_of!(Report, initial) == 8 && offset_of!(Report, enabled) == 12);
    assert!(offset_of!(Report, last) == 16 && offset_of!(Report, initial_rate) == 20);
    assert!(offset_of!(Report, last_rate) == 24 && offset_of!(Report, measured) == 28);
    assert!(size_of::<Range>() == 8 && align_of::<Range>() == 4);
    assert!(offset_of!(Range, low) == 0 && offset_of!(Range, high) == 4);
    assert!(size_of::<Rates>() == 8 && align_of::<Rates>() == 4);
    assert!(offset_of!(Rates, arm) == 0 && offset_of!(Rates, v3d) == 4);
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
/// A non-null pointer must span count aligned, initialized words of a
/// single immutable frame until return.
// SAFETY: The caller supplies the actual frame length independently of the reply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_frame(
    words: *const u32,
    count: u32,
    tag: u32,
    capacity: u32,
    required: u32,
) -> bool {
    if words.is_null() || count > u32::MAX / 4 {
        return false;
    }
    // SAFETY: The bounded frame fits isize on the 64-bit ABI.
    let words = unsafe { core::slice::from_raw_parts(words, count as usize) };
    property::frame(words, tag, capacity, required)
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

// SAFETY: mailbox.hpp supplies a scalar clock identifier.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_mailbox_display_clock(id: u32) -> bool {
    display::clock(id)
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

// SAFETY: clock_policy.hpp supplies a bool and an unsigned temperature.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_mailbox_throttled(hot: bool, milli_c: u32) -> bool {
    pectin_platform_firmware::clock_throttled(hot, milli_c)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: Never unwind through native code. The driver build rejects
    // reachable panic paths. Trap again if execution resumes.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
