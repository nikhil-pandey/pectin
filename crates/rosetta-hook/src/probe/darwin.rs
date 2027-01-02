//! Darwin arm64 signal frames and per-thread MAP_JIT protection.
use super::{MAP_PRIVATE, PROT_EXEC, PROT_READ, PROT_WRITE, Vector, handle};
use std::ffi::{c_int, c_void};
use std::mem::{offset_of, size_of_val};

// sys/mman.h and sys/signal.h. sigemptyset sets all bits to zero.
const MAP_JIT: c_int = 0x800;
const MAP_ANON: c_int = 0x1000;
const SA_SIGINFO: c_int = 0x40;
pub(super) const PROTECTION: c_int = PROT_READ | PROT_WRITE | PROT_EXEC;
pub(super) const FLAGS: c_int = MAP_PRIVATE | MAP_ANON | MAP_JIT;

#[repr(C)]
pub(super) struct Action {
    handler: *const c_void,
    mask: u32,
    flags: c_int,
}

pub(super) const ACTION: Action = Action {
    handler: undefined as *const c_void,
    mask: 0,
    flags: SA_SIGINFO,
};

// sys/_types/_ucontext.h, arm/_mcontext.h and mach/arm/_structs.h.
#[repr(C)]
struct Context {
    before_machine: [u64; 6],
    machine: *mut Machine,
}

#[repr(C, align(16))]
struct Machine {
    before_pc: [u64; 34],
    pc: u64,
    cpsr: u32,
    pad: u32,
    v: [Vector; 32],
    fpsr: u32,
    fpcr: u32,
}

const _: () = {
    assert!(size_of::<Action>() == 16);
    assert!(offset_of!(Action, mask) == 8 && offset_of!(Action, flags) == 12);
    assert!(offset_of!(Context, machine) == 48);
    assert!(offset_of!(Machine, pc) == 272);
    assert!(offset_of!(Machine, v) == 288);
    assert!(offset_of!(Machine, fpsr) == 800 && offset_of!(Machine, fpcr) == 804);
};

/// # Safety
/// Darwin supplies the suspended thread's writable ucontext and register
/// snapshot for the duration of the SA_SIGINFO callback.
unsafe extern "C" fn undefined(_: c_int, _: *mut c_void, context: *mut Context) {
    // SAFETY: Only the saved SIMD lanes, flags and PC are updated. A fault
    // outside the active page terminates before reading any instruction.
    unsafe {
        let state = (*context).machine;
        let flags = handle((*state).pc, &mut (*state).v, (*state).fpcr);
        (*state).fpsr |= flags;
        (*state).pc = (*state).pc.wrapping_add(4);
    }
}

// SAFETY: pthread.h and libkern/OSCacheControl.h on Apple Silicon.
unsafe extern "C" {
    fn pthread_jit_write_protect_np(enabled: c_int);
    fn sys_icache_invalidate(address: *mut u32, length: usize);
}

/// # Safety
/// The calling thread must exclusively own the MAP_JIT page, with room
/// for every word. The source buffer must be separate from that page.
pub(super) unsafe fn publish(page: *mut u32, words: &[u32]) {
    // SAFETY: Copy the checked prefix with execution disabled for this
    // thread. Restore execution before invalidating that exact range.
    unsafe {
        pthread_jit_write_protect_np(0);
        page.copy_from_nonoverlapping(words.as_ptr(), words.len());
        pthread_jit_write_protect_np(1);
        sys_icache_invalidate(page, size_of_val(words));
    }
}
