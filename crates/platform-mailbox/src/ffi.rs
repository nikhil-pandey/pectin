//! Native mailbox interface in native/mailbox.hpp and native/clock_policy.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, synchronous FIFO and property callbacks, and caller-owned buffers"
)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::clock::{Range, Rates};
use crate::display::{self, Diagnostic, Framebuffer};
use crate::property;
use crate::transport::{self, Fifo, Reply};

#[repr(C)]
pub struct Callbacks {
    now: unsafe extern "C" fn() -> u64,
    status: unsafe extern "C" fn() -> u32,
    read: unsafe extern "C" fn() -> u32,
    write: unsafe extern "C" fn(u32),
    delay: unsafe extern "C" fn(),
    wait: unsafe extern "C" fn(u64),
}

#[repr(C)]
pub struct Sender {
    context: *mut c_void,
    send: unsafe extern "C" fn(*mut c_void, *mut u32, u32) -> bool,
}

const _: () = {
    assert!(size_of::<Callbacks>() == 48 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, now) == 0 && offset_of!(Callbacks, status) == 8);
    assert!(offset_of!(Callbacks, read) == 16 && offset_of!(Callbacks, write) == 24);
    assert!(offset_of!(Callbacks, delay) == 32 && offset_of!(Callbacks, wait) == 40);
    assert!(size_of::<Sender>() == 16 && align_of::<Sender>() == 8);
    assert!(offset_of!(Sender, context) == 0 && offset_of!(Sender, send) == 8);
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

impl Fifo for Callbacks {
    fn now(&self) -> u64 {
        // SAFETY: The native monotonic clock stays live during mailbox calls.
        unsafe { (self.now)() }
    }

    fn status(&self) -> u32 {
        // SAFETY: The caller holds the lock on a mapped mailbox.
        unsafe { (self.status)() }
    }

    fn read(&self) -> u32 {
        // SAFETY: The caller owns the read FIFO under the same lock.
        unsafe { (self.read)() }
    }

    fn write(&self, message: u32) {
        // SAFETY: The caller published the request with a DMA barrier before send.
        unsafe { (self.write)(message) }
    }

    fn delay(&self) {
        // SAFETY: The native delay is valid while holding the mailbox lock.
        unsafe { (self.delay)() }
    }

    fn wait(&self, deadline: u64) {
        // SAFETY: Native interrupt synchronization borrows no Rust state.
        unsafe { (self.wait)(deadline) }
    }
}

/// # Safety
/// The callbacks must be live and non-throwing with exclusive FIFO access
/// under the native mailbox lock until return.
// SAFETY: vc_mailbox.cpp holds the lock across drain, DMA reuse and send.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_drain(io: &Callbacks, owed: u32) {
    transport::drain(io, owed);
}

/// # Safety
/// Hold the same lock and supply the same callbacks as for drain. The address
/// must identify the DMA arena containing the published request. The caller
/// must issue the completion barrier before reading the firmware's response.
// SAFETY: vc_mailbox.cpp owns all DMA accesses and passes only the bus address.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_send(io: &Callbacks, address: u32) -> Reply {
    transport::send(io, address)
}

impl Sender {
    fn exchange(&mut self, words: &mut [u32]) -> bool {
        // SAFETY: The paired synchronous callback borrows only this initialized
        // frame (at most 1024 words), never retaining it or exposing it to DMA.
        unsafe { (self.send)(self.context, words.as_mut_ptr(), words.len() as u32) }
    }
}

/// # Safety
/// Supply a paired, live sender whose non-throwing callback accesses only
/// the supplied frame during the callback. The aligned, initialized frame
/// must be exclusively writable for count words within one allocation.
// SAFETY: mailbox.hpp lends the sender and a separate local frame for one exchange.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_single(
    mut sender: Sender,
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
    property::single(words, tag, request_bytes, checked, |w| sender.exchange(w))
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
/// Supply a live, non-throwing synchronous sender as for single. The aligned
/// output records must be exclusively writable and disjoint from each other
/// and the sender. Neither record needs to contain initialized data.
// SAFETY: mailbox.hpp lends the native output and diagnostics for the negotiation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_mailbox_framebuffer(
    mut sender: Sender,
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
        |w| sender.exchange(w),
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
pub unsafe extern "C" fn pectin_mailbox_blank(mut sender: Sender, index: u32, blank: bool) -> bool {
    display::blank_selected(index, blank, |w| sender.exchange(w))
}

// SAFETY: mailbox.hpp supplies a scalar clock identifier.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_mailbox_display_clock(id: u32) -> bool {
    display::clock(id)
}

// SAFETY: clock_policy.hpp passes the checked range layout by value.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_mailbox_mhz(range: Range, mhz: u32) -> u32 {
    range.bounded_hz(mhz)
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
