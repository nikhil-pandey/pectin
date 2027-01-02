//! ARM64 execution and SIGILL handling from tests/cpu/rosetta_native.c at 9d60886b.
#![allow(
    unsafe_code,
    reason = "ARM64 instruction runner, JIT memory and SIGILL context"
)]

use super::{Code, State, emulate};
use crate::translate;
use pectin_kernel_el1::Vector;
use std::ffi::c_int;
use std::mem::{MaybeUninit, offset_of};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};

#[cfg(target_os = "macos")]
#[path = "darwin.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;

const PAGE_SIZE: usize = 16_384;
const CODE_BYTES: usize = 1024;
const LEAVE: u32 = 0xd61f_02a0; // BR X21 in rosetta_execute.S.
const SIGILL: c_int = 4;
const PROT_READ: c_int = 1;
const PROT_WRITE: c_int = 2;
const PROT_EXEC: c_int = 4;
const MAP_PRIVATE: c_int = 2;

static EXECUTABLE: AtomicPtr<u32> = AtomicPtr::new(null_mut());
static TRAPS: AtomicU64 = AtomicU64::new(0);

const _: () = {
    assert!(cfg!(target_has_atomic = "ptr") && cfg!(target_has_atomic = "64"));
    assert!(size_of::<State>() == 536 && align_of::<State>() == 8);
    assert!(offset_of!(State, v) == 0);
    assert!(offset_of!(State, nzcv) == 512);
    assert!(offset_of!(State, fpsr) == 520);
    assert!(offset_of!(State, fpcr) == 528);
};

// SAFETY: ARM64 sys/mman.h, signal.h and stdlib.h on both hosts.
// The assembly runner uses the offsets checked above.
unsafe extern "C" {
    fn mmap(
        address: *mut u32,
        length: usize,
        protection: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut u32;
    fn munmap(address: *mut u32, length: usize) -> c_int;
    fn sigaction(
        signal: c_int,
        action: *const platform::Action,
        previous: *mut platform::Action,
    ) -> c_int;
    fn _Exit(status: c_int) -> !;
    fn rosetta_execute(entry: *const u32, state: &mut State);
    fn x86_run(op: u32, wide: u32, values: &mut Vector, fpcr: u32) -> u32;
}

fn fail() -> ! {
    // SAFETY: _Exit is signal-safe and does not unwind through the handler.
    unsafe { _Exit(1) }
}

/// # Safety
/// The signal handler must supply the interrupted PC and exclusive vector
/// snapshot. Only rosetta_execute can be running inside the published page.
unsafe fn handle(pc: u64, v: &mut [Vector; 32], fpcr: u32) -> u32 {
    let start = EXECUTABLE.load(SeqCst);
    let offset = (pc as usize).wrapping_sub(start.addr());
    if start.is_null() || offset >= CODE_BYTES || !pc.is_multiple_of(4) {
        fail();
    }
    TRAPS.fetch_add(1, SeqCst);
    // SAFETY: The interrupted PC selects an aligned word of this private,
    // readable mapping. The signal frame exclusively owns the saved vectors.
    let word = unsafe { start.add(offset / 4).read() };
    match emulate(word, v, fpcr) {
        Some(flags @ 0..=255) => flags,
        _ => fail(),
    }
}

pub(super) fn scalar(op: u32, wide: u32, values: &mut Vector, fpcr: u32) -> u32 {
    if op >= 27 || wide > 1 {
        std::process::abort();
    }
    // SAFETY: Valid index and precision for the x86_float.S table, and two
    // initialized words borrowed exclusively for this synchronous call.
    unsafe { x86_run(op, wide, values, fpcr) }
}

pub(super) struct Runner {
    page: *mut u32,
    previous: MaybeUninit<platform::Action>,
    _owner: MutexGuard<'static, ()>,
}

impl Runner {
    pub(super) fn new() -> Self {
        static OWNER: Mutex<()> = Mutex::new(());
        let owner = OWNER.lock().unwrap();
        // SAFETY: Private anonymous mapping with the original host flags.
        // This guard owns both the page and the process-wide disposition.
        let page = unsafe {
            mmap(
                null_mut(),
                PAGE_SIZE,
                platform::PROTECTION,
                platform::FLAGS,
                -1,
                0,
            )
        };
        assert!(page.addr() != usize::MAX && !page.is_null());
        TRAPS.store(0, SeqCst);
        EXECUTABLE.store(page, SeqCst);
        // The old action is opaque. In particular, libc may leave part of the
        // signal mask uninitialized. Only sigaction will read it back.
        let mut previous = MaybeUninit::uninit();
        // SAFETY: Both buffers are live and disjoint. The handler has the
        // host's SA_SIGINFO ABI and uses the signal frame synchronously.
        if unsafe { sigaction(SIGILL, &platform::ACTION, previous.as_mut_ptr()) } != 0 {
            EXECUTABLE.store(null_mut(), SeqCst);
            // SAFETY: The installation failed before any entry could run.
            unsafe { munmap(page, PAGE_SIZE) };
            panic!("could not install SIGILL handler");
        }
        Self {
            page,
            previous,
            _owner: owner,
        }
    }

    pub(super) fn prepare(&mut self, compare: Option<u32>, word: u32, count: usize) -> Entry<'_> {
        // Only register arithmetic and the two comparison sequences can
        // reach the executable page. Random mark-check inputs stay in Rust.
        if let Some(compare) = compare {
            assert!(matches!(compare, 0x1e21_2000 | 0x1e61_2010));
            assert!(matches!(word, super::NOP | super::AXFLAG));
        } else {
            assert!(
                word & 0xffa0_0c00 == 0x1e20_0800
                    || word & 0xffa0_7c00 == 0x1e20_4000
                    || matches!(word & 0xffa0_fc00, 0x5e20_e400 | 0x7e20_e400 | 0x7ea0_e400)
                    || word & 0xffbe_7c00 == 0x1e28_4000
                    || word & 0x9fbf_ec00 == 0x0e21_e800
            );
        }
        let mut code = Code {
            words: &mut [0; CODE_BYTES / 4],
            len: 0,
        };
        if let Some(before) = compare {
            translate(&mut code, before);
        }
        translate(&mut code, word);
        assert_eq!(code.len, count + usize::from(compare.is_some()));
        code.append(LEAVE);
        // SAFETY: The initialized prefix fits the 1024-byte native limit.
        // The exclusive borrow prevents a call during a protection change.
        unsafe { platform::publish(self.page, code.history()) };
        Entry(self)
    }

    pub(super) fn traps(&self) -> u64 {
        TRAPS.load(SeqCst)
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        // SAFETY: All entries have returned. The successful installation
        // supplied this disposition, which is passed back unchanged.
        if unsafe { sigaction(SIGILL, self.previous.as_ptr(), null_mut()) } != 0 {
            fail();
        }
        let page = EXECUTABLE.swap(null_mut(), SeqCst);
        // SAFETY: Only this guard owns the mapping, and the handler is gone.
        if unsafe { munmap(page, PAGE_SIZE) } != 0 {
            fail();
        }
    }
}

pub(super) struct Entry<'a>(&'a mut Runner);

impl Entry<'_> {
    pub(super) fn execute(&mut self, state: &mut State) {
        // SAFETY: prepare accepts only the test's FP and flag operations.
        // Their translated register-only sequences end in BR X21, the return
        // address set by rosetta_execute.S. This mapping stays executable,
        // and the runner saves the callee-saved registers and borrows state.
        unsafe { rosetta_execute(self.0.page, state) };
    }
}
