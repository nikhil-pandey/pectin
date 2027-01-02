//! Aligned allocations, volatile cache-line neighbors and libc I/O.
#![allow(unsafe_code, reason = "alignment, volatile accesses and the pread ABI")]

use std::alloc::{Layout, alloc_zeroed};
use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_ulong, c_void};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::ptr::{null_mut, read_volatile, write_volatile};
use std::sync::atomic::{AtomicBool, Ordering};

// SAFETY: Darwin's stdlib.h, stdio.h, string.h and unistd.h use 64-bit
// unsigned long long, off_t and size_t on the target.
unsafe extern "C" {
    fn strtoul(text: *const c_char, end: *mut *mut c_char, base: c_int) -> c_ulong;
    fn strtoull(text: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
    fn pread(fd: c_int, buffer: *mut c_void, bytes: usize, offset: i64) -> isize;
    fn strerror(reason: c_int) -> *const c_char;
    #[link_name = "perror"]
    fn print_error(label: *const c_char);
}

pub(super) fn offset(value: &OsStr) -> i64 {
    let value = CString::new(value.as_bytes()).unwrap();
    // SAFETY: The argument is NUL-terminated. Base zero keeps the original
    // decimal, hex and octal handling.
    (unsafe { strtoull(value.as_ptr(), null_mut(), 0) } << 20) as i64
}

pub(super) fn rounds(value: &OsStr) -> u32 {
    let value = CString::new(value.as_bytes()).unwrap();
    // SAFETY: Parse the complete NUL-terminated argument with the original
    // strtoul base and unsigned truncation.
    unsafe { strtoul(value.as_ptr(), null_mut(), 0) as u32 }
}

pub(super) fn perror(label: &CStr) {
    // SAFETY: The name remains valid for the synchronous diagnostic.
    unsafe { print_error(label.as_ptr()) }
}

pub(super) fn error_text(reason: i32) -> String {
    // SAFETY: Darwin returns a terminated description. Copy the bytes after
    // joining the worker and before any further calls to strerror.
    unsafe { CStr::from_ptr(strerror(reason)) }
        .to_string_lossy()
        .into_owned()
}

pub(super) fn read_at(disk: &File, buffer: &mut [u8], from: i64) -> Result<(), i32> {
    // SAFETY: One pread writes at most the exclusively borrowed range. A short
    // read is itself a failure and must never be completed by a second call.
    let read = unsafe {
        pread(
            disk.as_raw_fd(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            from,
        )
    };
    if read == buffer.len() as isize {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().raw_os_error().unwrap())
    }
}

#[repr(C, align(16384))]
pub(super) struct Aligned<const N: usize>(pub [u8; N]);

impl<const N: usize> Aligned<N> {
    pub fn new() -> Result<Box<Self>, ()> {
        assert!(N > 0);
        // SAFETY: The nonzero layout matches Box<Self> and zero initializes
        // every byte. Check allocation failure before transferring ownership.
        let memory = unsafe { alloc_zeroed(Layout::new::<Self>()) };
        if memory.is_null() {
            return Err(());
        }
        // SAFETY: The global allocator returned an initialized, uniquely
        // owned block with exactly this type's size and page alignment.
        Ok(unsafe { Box::from_raw(memory.cast()) })
    }
}

pub(super) fn write_beside(before: &mut u8, after: &mut u8, stop: &AtomicBool) -> u64 {
    let mut lost = 0u64;
    let mut value = 0u8;
    while !stop.load(Ordering::Relaxed) {
        // SAFETY: The scoped worker alone owns these two initialized bytes.
        // Empty assembly is a compiler memory barrier, as in raw_read.c.
        unsafe {
            write_volatile(after, value);
            write_volatile(before, value);
            for _ in 0..32 {
                std::arch::asm!("", options(nostack, preserves_flags));
            }
            if read_volatile(before) != value || read_volatile(after) != value {
                lost = lost.wrapping_add(1);
            }
        }
        value = value.wrapping_add(1);
    }
    lost
}
