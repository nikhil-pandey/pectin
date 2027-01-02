//! Confine unaligned pointers, expected memory faults and pthreads to a
//! lifetime-bound view of a single private mmap.
#![allow(
    unsafe_code,
    reason = "Darwin virtual memory, pthreads and ARM64 atomics"
)]

use super::{THREADS, TIMES};
use std::arch::asm;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr::{null, null_mut};

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_PRIVATE: i32 = 2;
const MAP_ANON: i32 = 0x1000;
type Thread = *mut c_void;

// SAFETY: Darwin sys/mman.h uses size_t and off_t. pthread.h passes an
// opaque pointer per thread and invokes the C entry once with its context.
unsafe extern "C" {
    safe fn getpagesize() -> i32;
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut u8;
    fn munmap(address: *mut u8, length: usize) -> i32;
    fn mprotect(address: *mut u8, length: usize, protection: i32) -> i32;
    fn pthread_create(
        thread: &mut Thread,
        attributes: *const c_void,
        entry: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        context: *mut c_void,
    ) -> i32;
    fn pthread_join(thread: Thread, value: *mut *mut c_void) -> i32;
    fn _exit(status: i32) -> !;
}

pub(crate) struct Page {
    base: *mut u8,
    length: usize,
}

impl Page {
    pub(crate) fn new() -> Option<Self> {
        let length = usize::try_from(getpagesize()).ok()?;
        if length < 48 {
            return None;
        }
        // SAFETY: MAP_ANON with fd -1 maps a private zeroed page. Check
        // MAP_FAILED before exposing any part of the resulting storage.
        let base = unsafe {
            mmap(
                null_mut(),
                length,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANON,
                -1,
                0,
            )
        };
        if base.is_null() || base.addr() == usize::MAX {
            return None;
        }
        Some(Self { base, length })
    }

    pub(super) fn prefix(&mut self) -> &mut [u8; 48] {
        // SAFETY: This borrow excludes all Word views, the page is writable
        // and new checked that at least 48 initialized bytes are mapped.
        unsafe { &mut *self.base.cast() }
    }

    pub(super) fn word(&mut self, offset: usize) -> Word<'_> {
        assert!(offset <= 40);
        Word {
            at: self.base.wrapping_add(offset),
            _page: PhantomData,
        }
    }

    pub(super) fn read_only_add(mut self) -> i32 {
        // SAFETY: mprotect covers exactly this page. Consuming self prevents
        // creation of any further writable byte slices after protection.
        if unsafe { mprotect(self.base, self.length, PROT_READ) } != 0 {
            return 1;
        }
        let word = self.word(1);
        if word.load() != 0 {
            return 1;
        }
        // The child must terminate with SIGBUS on this instruction.
        word.add(1) as i32
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // SAFETY: No borrowed view or worker can outlive this mapping.
        unsafe { munmap(self.base, self.length) };
    }
}

pub(super) struct Word<'a> {
    at: *mut u8,
    _page: PhantomData<&'a mut Page>,
}

/// # Safety
/// Provide an eight-byte region of a live page. The only concurrent
/// accesses may be matching LDADDAL operations.
#[inline(always)]
unsafe fn add(at: *mut u8, value: u64) -> u64 {
    let old;
    // SAFETY: The instruction takes a byte address, with no aligned Rust
    // reference. A boundary or permission fault is observed by the parent.
    unsafe {
        asm!(
            "ldaddal {value}, {old}, [{at}]",
            value = in(reg) value,
            old = lateout(reg) old,
            at = in(reg) at,
            options(nostack, preserves_flags)
        )
    };
    old
}

impl Word<'_> {
    pub(super) fn add(&self, value: u64) -> u64 {
        // SAFETY: The word lies within one mapped page for the whole call.
        unsafe { add(self.at, value) }
    }

    pub(super) fn store(&self, value: u64) {
        // SAFETY: The address has eight bytes left in the live mapping.
        unsafe {
            asm!(
                "stlr {value}, [{at}]",
                value = in(reg) value,
                at = in(reg) self.at,
                options(nostack, preserves_flags)
            )
        };
    }

    pub(super) fn load(&self) -> u64 {
        let value;
        // SAFETY: The instruction reads eight mapped bytes at this address.
        unsafe {
            asm!(
                "ldar {value}, [{at}]",
                value = lateout(reg) value,
                at = in(reg) self.at,
                options(nostack, preserves_flags)
            )
        };
        value
    }

    pub(super) fn swap(&self, value: u64) -> u64 {
        let old;
        // SAFETY: SWPAL reads and writes the same eight-byte mapped region.
        unsafe {
            asm!(
                "swpal {value}, {old}, [{at}]",
                value = in(reg) value,
                old = lateout(reg) old,
                at = in(reg) self.at,
                options(nostack, preserves_flags)
            )
        };
        old
    }

    pub(super) fn compare_swap(&self, mut old: u64, value: u64) -> u64 {
        // SAFETY: CASAL updates the mapped word with register-only operands.
        unsafe {
            asm!(
                "casal {old}, {value}, [{at}]",
                old = inout(reg) old,
                value = in(reg) value,
                at = in(reg) self.at,
                options(nostack, preserves_flags)
            )
        };
        old
    }

    pub(super) fn load_rcpc(&self) -> u64 {
        let value;
        // SAFETY: LDAPR reads eight bytes within this mapping.
        unsafe {
            asm!(
                "ldapr {value}, [{at}]",
                value = lateout(reg) value,
                at = in(reg) self.at,
                options(nostack, preserves_flags)
            )
        };
        value
    }

    pub(super) fn store_unscaled(&self, value: u64) {
        // SAFETY: The -8 displacement cancels the register adjustment, so the
        // effective address is the same live word, even at an unaligned offset.
        unsafe {
            asm!(
                "stlur {value}, [{base}, #-8]",
                value = in(reg) value,
                base = in(reg) self.at.wrapping_add(8),
                options(nostack, preserves_flags)
            )
        };
    }

    pub(super) fn load_unscaled(&self) -> u64 {
        let value;
        // SAFETY: The +8 displacement brings the base back to this live word.
        unsafe {
            asm!(
                "ldapur {value}, [{base}, #8]",
                value = lateout(reg) value,
                base = in(reg) self.at.wrapping_sub(8),
                options(nostack, preserves_flags)
            )
        };
        value
    }

    pub(super) fn concurrent_adds(&self) -> bool {
        let mut workers = [null_mut(); THREADS];
        let mut started = 0;
        for worker in &mut workers {
            // SAFETY: The page stays mapped through all joins. Each worker
            // receives the same byte address and uses only atomic assembly.
            if unsafe { pthread_create(worker, null(), add_often, self.at.cast()) } != 0 {
                break;
            }
            started += 1;
        }
        for &worker in &workers[..started] {
            // SAFETY: Join each successfully created pthread exactly once.
            if unsafe { pthread_join(worker, null_mut()) } != 0 {
                // SAFETY: End the child before dropping a possibly live page.
                unsafe { _exit(1) };
            }
        }
        started == THREADS
    }
}

/// # Safety
/// The context must point to the shared eight-byte word until this thread joins.
unsafe extern "C" fn add_often(context: *mut c_void) -> *mut c_void {
    for _ in 0..TIMES {
        // SAFETY: concurrent_adds keeps the page alive and uses LDADDAL on
        // every worker. No Rust references to that memory exist during the loop.
        unsafe { add(context.cast(), 1) };
    }
    null_mut()
}
