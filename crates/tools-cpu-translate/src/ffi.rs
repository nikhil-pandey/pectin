//! Keep libc's block buffering. Line-buffered output can report a final flush
//! error as a short write, changing the converter's exit status.
#![allow(unsafe_code, reason = "C linkage for stdio and process startup")]

use core::ffi::{c_int, c_void};

// SAFETY: Darwin's _stdio.h maps stdin and stdout to __stdinp and __stdoutp.
// Linux stdio.h exports the pointers under their C names. FILE stays opaque.
// Both use size_t for element sizes and counts and int for stream status.
unsafe extern "C" {
    #[cfg_attr(target_os = "macos", link_name = "__stdinp")]
    static mut stdin: *mut c_void;
    #[cfg_attr(target_os = "macos", link_name = "__stdoutp")]
    static mut stdout: *mut c_void;
    fn fread(data: *mut c_void, size: usize, count: usize, stream: *mut c_void) -> usize;
    fn fwrite(data: *const c_void, size: usize, count: usize, stream: *mut c_void) -> usize;
    fn ferror(stream: *mut c_void) -> c_int;
    fn fflush(stream: *mut c_void) -> c_int;
}

pub(super) fn read(buffer: &mut [u8]) -> usize {
    // SAFETY: The single-threaded converter never replaces or closes stdin.
    // fread writes at most buffer.len() bytes and retains no slice pointer.
    unsafe { fread(buffer.as_mut_ptr().cast(), 1, buffer.len(), stdin) }
}

pub(super) fn write(buffer: &[u8]) -> usize {
    // SAFETY: The converter keeps stdout open and unchanged. fwrite reads
    // only the initialized slice and retains no pointer to it.
    unsafe { fwrite(buffer.as_ptr().cast(), 1, buffer.len(), stdout) }
}

pub(super) fn finish() -> i32 {
    // SAFETY: Both streams remain live and exclusive to the converter.
    // Preserve the input-error short circuit before the explicit flush.
    unsafe { i32::from(ferror(stdin) != 0 || fflush(stdout) != 0) }
}

// Enter through libc to preserve the caller's SIGPIPE disposition. Rust's
// usual process startup ignores that signal before calling main.
// SAFETY: This binary supplies the sole int main(void) entry point. It uses
// only libc streams and integer operations, without Rust runtime setup.
#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn main() -> i32 {
    super::convert()
}
