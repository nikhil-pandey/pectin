//! Native guard pages and the random sources used by sand_check.h.
#![allow(
    unsafe_code,
    reason = "libc page protections and the original host random streams"
)]

use core::ffi::{c_int, c_long};
use core::ptr::null_mut;
use core::slice;

// SAFETY: stdlib.h, unistd.h and sys/mman.h on ARM64 Linux and macOS.
// The standalone workload is the sole user of the seeded random stream.
unsafe extern "C" {
    pub(super) safe fn srandom(seed: u32);
    safe fn random() -> c_long;
    fn arc4random_buf(buffer: *mut u8, size: usize);
    safe fn getpagesize() -> c_int;
    fn mmap(
        addr: *mut u8,
        len: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut u8;
    fn mprotect(addr: *mut u8, len: usize, prot: c_int) -> c_int;
    fn munmap(addr: *mut u8, len: usize) -> c_int;
}

pub(super) fn below(limit: u32) -> u32 {
    random() as u32 % limit
}

pub(super) fn randomize(buffer: &mut [u8]) {
    // SAFETY: The slice is writable for exactly the supplied byte count.
    unsafe { arc4random_buf(buffer.as_mut_ptr(), buffer.len()) }
}

pub(super) struct Guarded {
    mapping: *mut u8,
    total: usize,
    offset: usize,
    len: usize,
}

impl Guarded {
    pub(super) fn new(len: usize) -> Self {
        const PROT_NONE: c_int = 0;
        const PROT_READ: c_int = 1;
        const PROT_WRITE: c_int = 2;
        const MAP_PRIVATE: c_int = 2;
        #[cfg(target_os = "macos")]
        const MAP_ANON: c_int = 0x1000;
        #[cfg(target_os = "linux")]
        const MAP_ANON: c_int = 0x20;

        let page = usize::try_from(getpagesize()).unwrap();
        assert!(len > 0 && len <= isize::MAX as usize / 2);
        let body = len.next_multiple_of(page);
        let total = page + body + page;
        // SAFETY: Request a new private anonymous mapping without a fixed address.
        let mapping = unsafe { mmap(null_mut(), total, PROT_NONE, MAP_PRIVATE | MAP_ANON, -1, 0) };
        assert!(!mapping.is_null() && mapping.addr() != usize::MAX);
        let buffer = Self {
            mapping,
            total,
            offset: page + body - len,
            len,
        };
        // SAFETY: Only the complete pages between the two guards become writable.
        let result = unsafe { mprotect(mapping.add(page), body, PROT_READ | PROT_WRITE) };
        assert_eq!(result, 0);
        buffer
    }

    pub(super) fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: Anonymous memory starts zeroed. The exclusive slice ends
        // immediately before the trailing guard and cannot outlive the mapping.
        unsafe { slice::from_raw_parts_mut(self.mapping.add(self.offset), self.len) }
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        // SAFETY: This owner holds the complete original mapping including both guards.
        unsafe { munmap(self.mapping, self.total) };
    }
}
