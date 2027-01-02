//! Borrow the Metal device's format buffers and use Darwin's process and file APIs.
#![allow(unsafe_code, reason = "native/diagnostics.h and Darwin libSystem")]

use crate::diagnostics::{self, Host, Logs};
use core::ffi::{CStr, c_char, c_void};
use core::slice;

static LOGS: Logs = Logs::new();

pub(crate) struct Darwin;

// SAFETY: LP64 signatures used by the freestanding Metal device. In particular,
// Darwin arm64 passes the creation mode in the variadic part of open.
unsafe extern "C" {
    fn getprogname() -> *const c_char;
    fn getenv(name: *const c_char) -> *const c_char;
    fn open(path: *const c_char, flags: i32, ...) -> i32;
    fn close(fd: i32) -> i32;
    fn write(fd: i32, data: *const c_void, bytes: usize) -> isize;
}

impl Host for Darwin {
    fn program(&self) -> Option<&CStr> {
        // SAFETY: libSystem lends the process name for synchronous use. The
        // plug-in never changes it and copies its bytes before returning.
        let name = unsafe { getprogname() };
        // SAFETY: A non-null name is terminated by libSystem.
        (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) })
    }

    fn requested(&self, key: &CStr) -> bool {
        // SAFETY: The key is terminated. Only inspect whether the result is null.
        !unsafe { getenv(key.as_ptr()) }.is_null()
    }

    fn open(&self, path: &CStr, flags: i32, mode: i32) -> i32 {
        // SAFETY: The path lives through open and mode is promoted to int.
        unsafe { open(path.as_ptr(), flags, mode) }
    }

    fn close(&self, fd: i32) {
        // SAFETY: The descriptor was just opened and was never published.
        unsafe { close(fd) };
    }

    fn write(&self, fd: i32, bytes: &[u8]) {
        // SAFETY: The entire line stays readable until write returns.
        unsafe { write(fd, bytes.as_ptr().cast(), bytes.len()) };
    }
}

/// # Safety
/// A non-null message must remain a readable terminated string through return.
// SAFETY: Only the Metal device calls this entry with its live format buffers.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_record(sink: u32, message: *const c_char) {
    let log = match sink {
        0 => &LOGS.compositor,
        1 => &LOGS.shell,
        2 => &LOGS.stub,
        _ => return,
    };
    if !message.is_null() {
        // SAFETY: The device owns this string for the entire write.
        log.record(&Darwin, unsafe { CStr::from_ptr(message) });
    }
}

// SAFETY: Sole declaration in native/diagnostics.h. No borrowed inputs.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_compositor_logging() -> bool {
    LOGS.compositor.available()
}

// SAFETY: Sole declaration in native/diagnostics.h. No borrowed inputs.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_shell_trace() -> bool {
    LOGS.shell_trace(&Darwin)
}

// SAFETY: The device passes its process classification and remaining bytes by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_frame_trace(window_server: bool, remaining: usize) -> bool {
    LOGS.frame_trace(&Darwin, window_server, remaining)
}

// SAFETY: The device passes its buffer size and snprintf result by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_frame_written(remaining: usize, requested: i32) -> usize {
    diagnostics::frame_written(remaining, requested)
}

/// # Safety
/// For a read of four through six bytes, text must point to that many
/// initialized bytes. A failed read never inspects the buffer.
// SAFETY: device.m passes read's signed result and the same seven-byte buffer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_trace_request(text: *const u8, length: isize) -> u32 {
    let Some(length) = diagnostics::request_size(length) else {
        return 0;
    };
    // SAFETY: Only the bytes successfully read are borrowed.
    diagnostics::request(unsafe { slice::from_raw_parts(text, length) })
}

// SAFETY: Only resource IDs cross this boundary, never retained textures.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_blur_consumer(target: u64, first: u64, second: u64) -> bool {
    diagnostics::blur_consumer(target, first, second)
}
