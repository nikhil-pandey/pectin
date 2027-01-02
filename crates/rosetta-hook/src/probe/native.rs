//! Native-only execution of the fixed ARM64 test cases.
#![allow(
    unsafe_code,
    reason = "ARM64 instruction runner, JIT memory and SIGILL context"
)]

use super::{Code, State, emulate};
use crate::translate;
use pectin_kernel_el1::Vector;
use std::mem::offset_of;
use std::sync::{Mutex, MutexGuard};

const LEAVE: u32 = 0xd61f_02a0; // BR X21 in rosetta_execute.S.

const _: () = {
    assert!(size_of::<State>() == 536 && align_of::<State>() == 8);
    assert!(offset_of!(State, v) == 0);
    assert!(offset_of!(State, nzcv) == 512);
    assert!(offset_of!(State, fpsr) == 520);
    assert!(offset_of!(State, fpcr) == 528);
};

// SAFETY: The native harness owns the mapping and the signal disposition
// until rosetta_end. The assembly runner uses the offsets checked above.
unsafe extern "C" {
    fn rosetta_begin(
        callback: unsafe extern "C" fn(u32, &mut [Vector; 32], u32) -> u32,
    ) -> *const u32;
    fn rosetta_prepare(words: *const u32, bytes: usize) -> i32;
    fn rosetta_execute(entry: *const u32, state: &mut State);
    fn rosetta_traps() -> u64;
    fn rosetta_end();
    fn x86_run(op: u32, wide: u32, values: &mut Vector, fpcr: u32) -> u32;
}

/// # Safety
/// The signal handler must lend the exclusive, aligned 32-vector register
/// snapshot from the interrupted thread until this callback returns.
unsafe extern "C" fn undefined(word: u32, v: &mut [Vector; 32], fpcr: u32) -> u32 {
    emulate(word, v, fpcr).unwrap_or(u32::MAX)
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
    page: *const u32,
    _owner: MutexGuard<'static, ()>,
}

impl Runner {
    pub(super) fn new() -> Self {
        static OWNER: Mutex<()> = Mutex::new(());
        let owner = OWNER.lock().unwrap();
        // SAFETY: Only this guard can own the process-wide probe. The callback
        // uses the live signal record synchronously, without allocation.
        let page = unsafe { rosetta_begin(undefined) };
        assert!(!page.is_null());
        Self {
            page,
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
            words: &mut [0; 256],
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
        let status = unsafe { rosetta_prepare(code.words.as_ptr(), code.len * 4) };
        assert_eq!(status, 0);
        Entry(self)
    }

    pub(super) fn traps(&self) -> u64 {
        // SAFETY: The native probe is installed for this guard's lifetime.
        unsafe { rosetta_traps() }
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        // SAFETY: All entries have returned. Restore the previous disposition
        // before unmapping and relinquishing the global lock.
        unsafe { rosetta_end() };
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
