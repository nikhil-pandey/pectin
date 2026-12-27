//! Keep libc's block buffering. Line-buffered output can report a final flush
//! error as a short write, changing the converter's exit status.
#![allow(
    unsafe_code,
    reason = "C linkage for stdio and the shared instruction policy"
)]

// SAFETY: kernel/translation/host_abi.c uses size_t for byte counts, int for
// stream status and uint32_t for instructions. All words are accepted. The
// status calls use the process's standard streams and have no preconditions.
unsafe extern "C" {
    pub(super) safe fn a76_kernel_instruction(word: u32) -> u32;
    pub(super) safe fn a76_input_error() -> i32;
    pub(super) safe fn a76_flush() -> i32;
    fn a76_read(data: *mut u8, bytes: usize) -> usize;
    fn a76_write(data: *const u8, bytes: usize) -> usize;
}

pub(super) fn read(buffer: &mut [u8]) -> usize {
    // SAFETY: fread writes at most the borrowed byte count and retains no pointer.
    unsafe { a76_read(buffer.as_mut_ptr(), buffer.len()) }
}

pub(super) fn write(buffer: &[u8]) -> usize {
    // SAFETY: fwrite reads the initialized slice synchronously without modifying it.
    unsafe { a76_write(buffer.as_ptr(), buffer.len()) }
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
