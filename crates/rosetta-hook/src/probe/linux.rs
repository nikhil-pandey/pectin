//! Linux AArch64 signal frames and write/execute transitions.
use super::{MAP_PRIVATE, PAGE_SIZE, PROT_EXEC, PROT_READ, PROT_WRITE, Vector, fail, handle};
use std::ffi::{c_int, c_void};
use std::mem::offset_of;
use std::ptr::null;

// sys/mman.h, bits/sigaction.h and asm/sigcontext.h.
const MAP_ANON: c_int = 0x20;
const SA_SIGINFO: c_int = 4;
const FPSIMD_MAGIC: u32 = 0x4650_8001;
pub(super) const PROTECTION: c_int = PROT_READ | PROT_WRITE;
pub(super) const FLAGS: c_int = MAP_PRIVATE | MAP_ANON;

#[repr(C)]
pub(super) struct Action {
    handler: *const c_void,
    mask: [u64; 16],
    flags: c_int,
    restorer: *const c_void,
}

pub(super) const ACTION: Action = Action {
    handler: undefined as *const c_void,
    mask: [0; 16],
    flags: SA_SIGINFO,
    restorer: null(),
};

// sys/ucontext.h embeds mcontext_t. The original probe requires the first
// 16-byte-aligned extension record in __reserved to contain the FP state.
#[repr(C)]
struct Context {
    before_machine: [u64; 22],
    machine: Machine,
}

#[repr(C)]
struct Machine {
    before_pc: [u64; 33],
    pc: u64,
    pstate: u64,
    first: FpSimd,
}

#[repr(C, align(16))]
struct FpSimd {
    magic: u32,
    size: u32,
    fpsr: u32,
    fpcr: u32,
    v: [Vector; 32],
}

const _: () = {
    assert!(size_of::<Action>() == 152);
    assert!(offset_of!(Action, mask) == 8 && offset_of!(Action, flags) == 136);
    assert!(offset_of!(Action, restorer) == 144);
    assert!(offset_of!(Context, machine) == 176);
    assert!(offset_of!(Machine, pc) == 264 && offset_of!(Machine, first) == 288);
    assert!(size_of::<FpSimd>() == 528 && offset_of!(FpSimd, magic) == 0);
    assert!(offset_of!(FpSimd, fpsr) == 8 && offset_of!(FpSimd, fpcr) == 12);
    assert!(offset_of!(FpSimd, v) == 16);
};

/// # Safety
/// Linux supplies the interrupted thread's live, writable ucontext and
/// extension area for the duration of this SA_SIGINFO callback.
unsafe extern "C" fn undefined(_: c_int, _: *mut c_void, context: *mut Context) {
    // SAFETY: Validate the first record before accessing the saved lanes.
    // Only the active probe may execute from its private code page.
    unsafe {
        let state = &raw mut (*context).machine;
        let fp = &raw mut (*state).first;
        if (*fp).magic != FPSIMD_MAGIC {
            fail();
        }
        let flags = handle((*state).pc, &mut (*fp).v, (*fp).fpcr);
        (*fp).fpsr |= flags;
        (*state).pc = (*state).pc.wrapping_add(4);
    }
}

// SAFETY: sys/mman.h and the AArch64 compiler runtime's __clear_cache
// entry used by __builtin___clear_cache. The end address is exclusive.
unsafe extern "C" {
    fn mprotect(address: *mut u32, length: usize, protection: c_int) -> c_int;
    fn __clear_cache(start: *mut u32, end: *mut u32);
}

/// # Safety
/// The caller must exclusively own a PAGE_SIZE mapping, with space for
/// the initialized words and no overlap with their source.
pub(super) unsafe fn publish(page: *mut u32, words: &[u32]) {
    // SAFETY: No entry is live while writing. Both protection transitions
    // cover exactly the mapping. Enter code only after cache maintenance.
    unsafe {
        assert_eq!(mprotect(page, PAGE_SIZE, PROT_READ | PROT_WRITE), 0);
        page.copy_from_nonoverlapping(words.as_ptr(), words.len());
        assert_eq!(mprotect(page, PAGE_SIZE, PROT_READ | PROT_EXEC), 0);
        __clear_cache(page, page.add(words.len()));
    }
}
