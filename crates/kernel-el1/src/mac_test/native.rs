//! The Mac executes a fixed table of instruction/RET pairs. A runner only
//! accepts entries from its own table and a matching register snapshot.
#![allow(unsafe_code, reason = "Darwin and ARM64 assembly interfaces")]

use crate::float::Vector;
use std::ffi::{c_char, c_int, c_void};
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::Mutex;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ArithmeticState {
    pub v: Vector,
    pub x: u64,
    pub nzcv: u64,
    pub fpsr: u64,
    pub fpcr: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct FloatState<const N: usize> {
    pub v: [Vector; N],
    pub fpsr: u64,
    pub fpcr: u64,
}

const _: () = {
    assert!(size_of::<ArithmeticState>() == 48);
    assert!(offset_of!(ArithmeticState, x) == 16);
    assert!(offset_of!(ArithmeticState, nzcv) == 24);
    assert!(offset_of!(ArithmeticState, fpsr) == 32);
    assert!(offset_of!(ArithmeticState, fpcr) == 40);
    assert!(size_of::<FloatState<2>>() == 48);
    assert!(offset_of!(FloatState<2>, fpsr) == 32);
    assert!(offset_of!(FloatState<2>, fpcr) == 40);
    assert!(size_of::<FloatState<3>>() == 64);
    assert!(offset_of!(FloatState<3>, fpsr) == 48);
    assert!(offset_of!(FloatState<3>, fpcr) == 56);
};

// SAFETY: mac_instructions.S checks the lengths and uses the offsets above.
// The other declarations match complex_probe.c, the EL1 assembly and sys/sysctl.h.
unsafe extern "C" {
    static arithmetic_entries: [[u32; 2]; 1050];
    static x86_entries: [[u32; 2]; 36];
    static complex_entries: [[u32; 2]; 248];
    fn arithmetic_execute(code: *const u32, state: &mut ArithmeticState);
    fn x86_execute(code: *const u32, state: &mut FloatState<2>);
    fn complex_execute(code: *const u32, state: &mut FloatState<3>);
    fn complex_runs(code: *const u32) -> c_int;
    fn x86_run(operation: u32, wide: u32, values: &mut Vector, fpcr: u32) -> u32;
    fn vector_run(
        operation: u32,
        size: u32,
        d: &mut Vector,
        n: &Vector,
        m: &Vector,
        fpcr: u32,
    ) -> u32;
    fn sysctlbyname(
        name: *const c_char,
        out: *mut c_void,
        len: &mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> c_int;
}

pub(super) struct Entry<S> {
    code: &'static [u32; 2],
    execute: unsafe extern "C" fn(*const u32, &mut S),
}

impl<S> Entry<S> {
    pub fn word(&self) -> u32 {
        self.code[0]
    }

    pub fn run(&self, state: &mut S) {
        // SAFETY: The private constructors pair immutable, executable code with
        // the correct runner. It updates only the borrowed snapshot.
        unsafe { (self.execute)(self.code.as_ptr(), state) }
    }
}

impl Entry<FloatState<3>> {
    pub fn runs(&self) -> bool {
        static PROBE: Mutex<()> = Mutex::new(());
        let _guard = PROBE.lock().unwrap();
        // SAFETY: Only one native probe owns the signal disposition and jump
        // buffer. Both the trap and the landing point are below this call.
        match unsafe { complex_runs(self.code.as_ptr()) } {
            0 => false,
            1 => true,
            _ => panic!("could not install SIGILL handler"),
        }
    }
}

pub(super) fn arithmetic() -> impl Iterator<Item = Entry<ArithmeticState>> {
    // SAFETY: Read-only text, 1050 aligned instruction pairs.
    unsafe { &arithmetic_entries }.iter().map(|code| Entry {
        code,
        execute: arithmetic_execute,
    })
}

pub(super) fn x86() -> impl Iterator<Item = Entry<FloatState<2>>> {
    // SAFETY: Read-only text, 36 aligned instruction pairs.
    unsafe { &x86_entries }.iter().map(|code| Entry {
        code,
        execute: x86_execute,
    })
}

pub(super) fn complex() -> impl Iterator<Item = Entry<FloatState<3>>> {
    // SAFETY: Read-only text, 248 aligned instruction pairs.
    unsafe { &complex_entries }.iter().map(|code| Entry {
        code,
        execute: complex_execute,
    })
}

pub(super) fn scalar(operation: u32, wide: u32, values: &mut Vector, fpcr: u32) -> u32 {
    assert!(operation < 27 && wide <= 1);
    // SAFETY: Valid x86_float.S table index and exclusive 16-byte snapshot.
    unsafe { x86_run(operation, wide, values, fpcr) }
}

pub(super) fn vector(
    operation: u32,
    size: u32,
    d: &mut Vector,
    n: &Vector,
    m: &Vector,
    fpcr: u32,
) -> u32 {
    assert!(operation <= 1 && (1..=3).contains(&size));
    // SAFETY: FMLA or FADD on half, single or double lanes in complex_float.S.
    // All snapshots are live and only the independent destination is written.
    unsafe { vector_run(operation, size, d, n, m, fpcr) }
}

pub(super) fn has_afp() -> bool {
    let mut supported: c_int = 0;
    let mut len = size_of::<c_int>();
    // SAFETY: The NUL-terminated name selects an integer. The output is
    // writable for len bytes, and a null new value makes this read-only.
    let status = unsafe {
        sysctlbyname(
            c"hw.optional.arm.FEAT_AFP".as_ptr(),
            (&raw mut supported).cast(),
            &mut len,
            null_mut(),
            0,
        )
    };
    status == 0 && supported != 0
}
