//! Apple Silicon instruction support probe from tests/cpu/complex_probe.c at f49c352f.
//! Darwin's signal return restores the interrupted thread's mask and registers.
//! Skip a reserved instruction by returning to the RET in the same table entry.

use super::{Entry, FloatState};
use std::arch::asm;
use std::ffi::{c_int, c_void};
use std::mem::{MaybeUninit, offset_of};
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

// Darwin sys/signal.h and signal.h. An empty sigset_t is zero.
const SIGILL: c_int = 4;
const SA_SIGINFO: c_int = 0x40;
const SI_USER: c_int = 0x10001;

#[repr(C)]
struct Action {
    handler: *const c_void,
    mask: u32,
    flags: c_int,
}

// Only the prefixes through the fields accessed by this handler are needed.
#[repr(C)]
struct SignalInfo {
    signal: c_int,
    errno: c_int,
    code: c_int,
}

// sys/_types/_ucontext.h, arm/_mcontext.h and mach/arm/_structs.h on arm64.
#[repr(C)]
struct Context {
    before_machine: [u64; 6],
    machine: *mut Machine,
}

#[repr(C)]
struct Machine {
    exception: [u64; 2],
    x: [u64; 29],
    fp: u64,
    lr: u64,
    sp: u64,
    pc: u64,
}

const _: () = {
    assert!(cfg!(target_has_atomic = "ptr"));
    assert!(size_of::<Action>() == 16);
    assert!(offset_of!(Action, mask) == 8 && offset_of!(Action, flags) == 12);
    assert!(offset_of!(SignalInfo, code) == 8);
    assert!(offset_of!(Context, machine) == 48);
    assert!(offset_of!(Machine, x) + 10 * size_of::<u64>() == 96);
    assert!(offset_of!(Machine, pc) == 272);
};

// SAFETY: Darwin signal.h and stdlib.h. The saved action is opaque and is
// passed back to sigaction unchanged, including any sentinel handler value.
unsafe extern "C" {
    fn sigaction(signal: c_int, action: *const Action, previous: *mut Action) -> c_int;
    fn _Exit(status: c_int) -> !;
}

// Pointer-width atomics are lock-free on Apple Silicon. The signal handler
// never locks the probe mutex or dereferences either published address.
static ENTRY: AtomicUsize = AtomicUsize::new(0);
static SNAPSHOT: AtomicUsize = AtomicUsize::new(0);

/// # Safety
/// Darwin must supply the live siginfo and writable ARM64 machine context
/// of the interrupted thread as specified for a SA_SIGINFO handler.
unsafe extern "C" fn undefined(signal: c_int, info: *const SignalInfo, context: *mut Context) {
    let entry = ENTRY.load(SeqCst);
    // SAFETY: Only the documented fields of the signal frame are read.
    // complex_execute keeps the probing thread's own stack snapshot in X10.
    let (code, machine, pc, x10) = unsafe {
        let machine = (*context).machine;
        ((*info).code, machine, (*machine).pc, (*machine).x[10])
    };
    if entry == 0 || code == SI_USER || pc != entry as u64 || x10 != SNAPSHOT.load(SeqCst) as u64 {
        // SAFETY: _Exit is signal-safe. A trap elsewhere, including on
        // another harness thread, must fail the process immediately.
        unsafe { _Exit(128_i32.wrapping_add(signal)) }
    }
    ENTRY.store(0, SeqCst);
    // SAFETY: mac_instructions.S supplies an aligned instruction/RET pair.
    // Normal signal return resumes in complex_execute via this RET.
    unsafe { (*machine).pc = pc.wrapping_add(4) }
}

pub(super) fn runs(entry: &Entry<FloatState<3>>) -> bool {
    static PROBE: Mutex<()> = Mutex::new(());
    let _guard = PROBE.lock().unwrap();
    let mut snapshot = FloatState {
        v: [[0; 2]; 3],
        fpsr: 0,
        fpcr: 0,
    };
    let action = Action {
        handler: undefined as *const c_void,
        mask: 0,
        flags: SA_SIGINFO,
    };
    let mut previous = MaybeUninit::uninit();
    let (fpcr, fpsr): (u64, u64);
    // SAFETY: Both registers are readable by this thread at EL0.
    unsafe { asm!("mrs {0}, fpcr", "mrs {1}, fpsr", out(reg) fpcr, out(reg) fpsr) }
    // SAFETY: Only one probe owns the disposition. Both buffers are live
    // and disjoint. The handler has the three-argument SA_SIGINFO ABI.
    if unsafe { sigaction(SIGILL, &action, previous.as_mut_ptr()) } != 0 {
        panic!("could not install SIGILL handler");
    }
    SNAPSHOT.store((&raw mut snapshot).addr(), SeqCst);
    ENTRY.store(entry.code.as_ptr().addr(), SeqCst);
    entry.run(&mut snapshot);
    let ran = ENTRY.swap(0, SeqCst) != 0;
    SNAPSHOT.store(0, SeqCst);
    // SAFETY: Restore this thread's original state on both return paths.
    unsafe { asm!("msr fpcr, {0}", "msr fpsr, {1}", in(reg) fpcr, in(reg) fpsr) }
    // SAFETY: Successful installation initialized the previous disposition.
    if unsafe { sigaction(SIGILL, previous.as_ptr(), null_mut()) } != 0 {
        // SAFETY: The process cannot continue with the probe installed.
        unsafe { _Exit(1) }
    }
    ran
}
