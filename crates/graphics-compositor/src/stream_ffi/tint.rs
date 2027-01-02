//! Darwin IOKit and the Metal device's autoreleased tint conversion callback.
use crate::tint::Connection;
use core::ffi::c_void;
use core::ptr::null_mut;

// SAFETY: IOKitLib.h and unistd.h on Darwin. No buffer escapes the call.
unsafe extern "C" {
    fn IOConnectCallScalarMethod(
        connection: u32,
        selector: u32,
        input: *const u64,
        inputs: u32,
        output: *mut u64,
        outputs: *mut u32,
    ) -> i32;
    safe fn usleep(microseconds: u32) -> i32;
}

struct Port(u32);

impl Connection for Port {
    fn scalar(&self, selector: u32, input: &[u64], output: &mut [u64]) -> i32 {
        let mut count = output.len() as u32;
        let (words, length) = if output.is_empty() {
            (null_mut(), null_mut())
        } else {
            (output.as_mut_ptr(), &raw mut count)
        };
        // SAFETY: Direct scanout borrows four or five inputs and at most
        // three output words. A handoff requires both output pointers null.
        unsafe {
            IOConnectCallScalarMethod(
                self.0,
                selector,
                input.as_ptr(),
                input.len() as u32,
                words,
                length,
            )
        }
    }

    fn pause(&self, microseconds: u32) {
        usleep(microseconds);
    }
}

type Draw = unsafe extern "C" fn(*mut c_void, u32, u32) -> u32;

/// # Safety
/// The worker keeps the wait connection and retained device live until the
/// loop ends. The callback must accept the supplied device and never unwind.
// SAFETY: tint.h declares this entry for rv_tint_main on its own thread.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_follow_tints(waiting: u32, draw: Draw, device: *mut c_void) -> i32 {
    Port(waiting).follow(|display, surface| {
        // SAFETY: rv_tint_draw uses the retained device synchronously,
        // creating and draining one autorelease pool per conversion.
        unsafe { draw(device, display, surface) }
    })
}

/// # Safety
/// Hold the scanout lock and lend the selected buffer's conversion history
/// until the synchronous handoff returns.
// SAFETY: Unique tint.h handoff with checked status and selector values.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_end_tint(
    connection: u32,
    drawn: i32,
    surface: u32,
    buffer: u32,
    job: u64,
    display: u32,
    holds: &mut u32,
) -> u32 {
    Port(connection).handoff(drawn, surface, buffer, job, display, holds)
}
