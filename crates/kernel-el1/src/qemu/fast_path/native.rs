//! The assembly runner enters EL0 and returns after an SVC on the same CPU.
#![allow(
    unsafe_code,
    reason = "EL0 entry, exception callbacks and assembly globals"
)]

use super::{BASE, FP_ON, KEPT_SITES, Random, User, Workload, print, print_hex, reference};
use core::arch::asm;
use core::ptr;

// SAFETY: fast_path.S reads eight physical, virtual and length triples.
#[unsafe(export_name = "ptov_table")]
static mut RANGES: [[u64; 3]; 8] = [[0; 3]; 8];
// SAFETY: Unique physical base for the same assembly's alternate lookup.
#[unsafe(export_name = "gphys_base")]
static mut PHYSICAL: u64 = 0;
// SAFETY: Unique kernel virtual base for the alternate lookup.
#[unsafe(export_name = "gvirt_base")]
static mut VIRTUAL: u64 = 0;
// SAFETY: Unique size in bytes for the alternate lookup.
#[unsafe(export_name = "real_phys_size")]
static mut SIZE: u64 = 0;
// SAFETY: The assembly reads this aligned pointer to the FlagM table.
#[unsafe(export_name = "pectin_kept_sites")]
static mut TABLE: *mut u64 = ptr::null_mut();
// SAFETY: fast_path_entry.S loads this 64-bit value before eret.
#[unsafe(export_name = "user_cpacr")]
static mut CPACR: u64 = FP_ON;

static mut THREAD: [u64; 0x280 / 8] = [0; 0x280 / 8];
static mut KEPT: [u64; KEPT_SITES] = [0; KEPT_SITES];
static mut SLOW: u32 = 0;
static mut AFTER: User = User {
    x: [0; 31],
    elr: 0,
    spsr: 0,
    esr: 0,
    fpsr: 0,
    fpcr: 0,
    v: [[0; 2]; 32],
};

#[repr(C, align(4096))]
struct Code([u32; 2]);
static mut CODE: Code = Code([0; 2]);

// SAFETY: The assembly expects the checked 800-byte User and two scalar
// operands respectively. All borrows end on return to the caller at EL1.
unsafe extern "C" {
    fn run_user(user: &User);
    fn x86_run(operation: u32, wide: u32, values: &mut [u64; 2], fpcr: u32) -> u32;
}

pub(super) fn scalar(op: u32, wide: u32, pair: &mut [u64; 2], fpcr: u32) -> u32 {
    assert!(op < 27 && wide < 2);
    // SAFETY: These indices select a pair in x86_float.S. The caller owns
    // the operands and FP is enabled whenever the reference model runs.
    unsafe { x86_run(op, wide, pair, fpcr) }
}

pub(super) fn cpacr(value: u64) {
    // SAFETY: Only the test CPU writes the word, between EL0 entries.
    unsafe { CPACR = value }
}

pub(super) fn thread(translated: u64, bound: u64) {
    // SAFETY: The offsets used by the assembly fit the fixture thread.
    // Only this CPU uses the thread, and the assembly is idle.
    unsafe {
        THREAD[0x120 / 8] = translated;
        THREAD[0x270 / 8] = bound;
    }
}

pub(super) fn translated() -> bool {
    // SAFETY: The current CPU owns this fixture's only thread.
    unsafe { THREAD[0x120 / 8] != 0 }
}

pub(super) fn publish_table() -> u64 {
    // SAFETY: KEPT has all 16384 entries and outlives every guest entry.
    unsafe { TABLE = (&raw mut KEPT).cast() }
    (&raw mut CODE) as u64
}

pub(super) fn keep(slot: usize, pa: u64) {
    // SAFETY: Only this CPU updates KEPT, between assembly calls.
    unsafe { KEPT[slot] = pa }
}

pub(super) fn range_size(length: u64) {
    // SAFETY: The first range belongs to this CPU while at EL1.
    unsafe { RANGES[0][2] = length }
}

pub(super) fn direct_map(base: u64, bytes: u64) {
    assert!(matches!(base, 0 | BASE));
    // SAFETY: The test CPU updates the assembly globals only between
    // entries and only selects identity mapping or an absent map.
    unsafe {
        PHYSICAL = BASE;
        VIRTUAL = base;
        SIZE = bytes;
    }
}

pub(super) fn prepare(word: u32) -> u64 {
    // Only the fixture's flag, FP and deliberately undefined words may run.
    assert!(
        matches!(
            word,
            0 | 0x0400_0000 | 0xd500_401f | 0xd500_403f | 0xd500_405f
        ) || word & 0xffff_bc1f == 0x3a00_080d
            || word & 0xffe0_7c10 == 0xba00_0400
            || word & 0xffff_fc00 == 0x1e7e_0000
            || word & 0xffbe_7c00 == 0x1e28_4000
            || word & 0x9fbf_ec00 == 0x0e21_e800
            || word & 0xffa0_0c00 == 0x9e20_0800
            || word & 0xffa0_7c00 == 0x9e20_4000
            || matches!(word & 0xffa0_fc00, 0x5ea0_e400 | 0x5e20_ec00 | 0x5ea0_ec00)
    );
    // SAFETY: Only the test CPU updates this pair while execution is at
    // EL1. Publish both words and invalidate the local instruction cache.
    unsafe {
        ptr::write_volatile(&raw mut CODE.0[0], word);
        ptr::write_volatile(&raw mut CODE.0[1], 0xd400_0001); // SVC #0
        asm!("dsb sy", "ic iallu", "dsb sy", "isb", options(nostack));
    }
    (&raw mut CODE) as u64
}

pub(super) fn execute(before: &User) -> (User, u32) {
    assert_eq!(before.elr, (&raw mut CODE) as u64);
    // SAFETY: prepare installed the bounded instruction pair. run_user
    // borrows the initial state, and the final SVC callback records AFTER
    // before assembly restores this CPU's caller registers and SP.
    unsafe {
        SLOW = 0;
        run_user(before);
        (AFTER, SLOW)
    }
}

fn unexpected(esr: u64, elr: u64) {
    print("FAIL exception ");
    print_hex(esr);
    print_hex(elr);
    print("\n");
}

// SAFETY: fast_path_entry.S supplies ESR_EL1 and ELR_EL1 in x0 and x1.
#[unsafe(no_mangle)]
extern "C" fn unexpected_exception(esr: u64, elr: u64) {
    unexpected(esr, elr);
}

/// # Safety
/// xnu_el0_sync supplies the exclusive, initialized stack snapshot.
// SAFETY: The runner resumes the guest on 0 or returns to EL1 on 1.
#[unsafe(no_mangle)]
unsafe extern "C" fn user_exception(user: &mut User) -> i32 {
    if user.esr >> 26 == 0x15 {
        // SAFETY: The synchronous caller waits for this CPU's snapshot.
        unsafe { AFTER = *user }
        return 1;
    }
    if user.esr >> 26 != 0 {
        unexpected(user.esr, user.elr);
    }
    // SAFETY: This CPU owns the counter and instruction slot until eret.
    let word = unsafe {
        SLOW += 1;
        ptr::read_volatile(&raw const CODE.0[0])
    };
    reference::emulate(user, word, translated());
    0
}

// SAFETY: fast_path_entry.S enters once with a stack, vectors and FP enabled.
#[unsafe(no_mangle)]
extern "C" fn test() {
    // SAFETY: The test owns these globals at EL1. The zeroed thread remains
    // live for all the entries, with an initial identity-mapped range.
    unsafe {
        RANGES[0] = [BASE; 3];
        asm!("msr tpidr_el1, {}", in(reg) &raw mut THREAD, options(nostack));
    }
    Workload {
        rng: Random::new(),
        cases: 0,
        failures: 0,
    }
    .run();
}
