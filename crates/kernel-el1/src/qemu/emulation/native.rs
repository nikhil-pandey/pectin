//! EL1 memory, page-table and vector interface for the four-CPU fixture.
#![allow(
    unsafe_code,
    reason = "test-only EL1 registers, page aliases and vectors"
)]

use super::*;
use crate::context::Context;
use crate::{entry, user_access};
use core::arch::asm;
use core::ptr;

#[repr(C, align(4096))]
struct Page([u8; PAGE]);
#[repr(C, align(4096))]
struct Table([u64; 512]);

// The ninth page is the private copy used by the mock page-fault handler.
static mut MEMORY: [Page; PAGES + 1] = [const { Page([0; PAGE]) }; PAGES + 1];
static mut L0: Table = Table([0; 512]);
static mut L1: Table = Table([0; 512]);
static mut L2: Table = Table([0; 512]);
static mut L3: Table = Table([0; 512]);

// SAFETY: emulation_entry.S owns the guest transitions, program and recovery
// labels. unaligned.S provides the access bounds, complex_float.S the FP unit.
unsafe extern "C" {
    fn run_user(frame: &mut Frame);
    fn other_start();
    static user_access_start: u8;
    static user_access_end: u8;
    static recovery: u8;
    static programs: [u32; 26];
    static byte_adder: u32;
    static store_loop: u32;
    static load_loop: u32;
    fn vector_run(
        op: u32,
        size: u32,
        d: &mut [u64; 2],
        n: &[u64; 2],
        m: &[u64; 2],
        fpcr: u32,
    ) -> u32;
}

fn page_address(page: usize) -> *mut u8 {
    assert!(page <= COPY);
    (&raw mut MEMORY).cast::<u8>().wrapping_add(page * PAGE)
}

pub(super) fn read<const N: usize>(page: usize, at: usize) -> [u8; N] {
    assert!(at <= PAGE && N <= PAGE - at);
    let source = page_address(page).wrapping_add(at);
    // SAFETY: The caller reads initialized test bytes between guest runs.
    // Volatile byte loads match the original unaligned memory comparisons.
    core::array::from_fn(|i| unsafe { source.add(i).read_volatile() })
}

pub(super) fn write(page: usize, at: usize, bytes: &[u8]) {
    assert!(at <= PAGE && bytes.len() <= PAGE - at);
    let target = page_address(page).wrapping_add(at);
    // SAFETY: The primary writes one idle page from a disjoint local slice.
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len()) }
}

pub(super) fn copy_page(page: usize) {
    assert!(page < PAGES);
    // SAFETY: Only the single-CPU fault tests request a private copy. The
    // original and copy are separate, aligned, initialized pages.
    unsafe { ptr::copy_nonoverlapping(page_address(page), page_address(COPY), PAGE) }
}

pub(super) fn set_code(page: usize, at: usize, words: &[u32]) {
    assert!(at <= PAGE && words.len() <= (PAGE - at) / 4 && at.is_multiple_of(4));
    let target = page_address(page).wrapping_add(at).cast();
    // SAFETY: Only the primary CPU changes guest code, before any worker
    // enters it. Both ranges are aligned and the target stays on its page.
    unsafe { ptr::copy_nonoverlapping(words.as_ptr(), target, words.len()) }
    publish();
}

fn publish() {
    // SAFETY: Complete guest code writes and invalidate instruction aliases.
    unsafe { asm!("dsb ish", "ic ialluis", "dsb ish", "isb", options(nostack)) }
}

pub(super) fn install_programs() -> [u64; 4] {
    let first = (&raw const programs) as u64;
    // SAFETY: emulation_entry.S checks the size of this aligned code array.
    // It remains immutable throughout the primary CPU's copy.
    set_code(CODE, 0, unsafe { &programs });
    [
        first,
        (&raw const byte_adder) as u64,
        (&raw const store_loop) as u64,
        (&raw const load_loop) as u64,
    ]
    .map(|pc| USER + (pc - first))
}

pub(super) fn observed() -> (u64, u64) {
    let a: u64;
    let b: u64;
    // SAFETY: Use separate physical loads of the aligned pair. Workers may
    // concurrently modify these bytes through their user aliases.
    unsafe {
        asm!("ldr {a}, [{page}]", "ldr {b}, [{page}, #8]",
            page = in(reg) page_address(DATA), a = out(reg) a, b = out(reg) b, options(nostack))
    }
    (a, b)
}

#[repr(C, align(32))]
struct Secret([u64; 4]);
static mut SECRET: Secret = Secret([0; 4]);

pub(super) fn reset_secret() -> u64 {
    // SAFETY: Only the primary initializes this EL1-only region, before
    // the access attempt and with no concurrent guest execution.
    unsafe { ptr::write_bytes((&raw mut SECRET).cast::<u8>(), 0x11, 32) }
    (&raw mut SECRET) as u64
}

pub(super) fn secret_words() -> (u64, u64) {
    // SAFETY: This is always EL1-only memory. Only the primary probes it.
    unsafe {
        (
            ptr::read_volatile(&raw const SECRET.0[0]),
            ptr::read_volatile(&raw const SECRET.0[1]),
        )
    }
}

pub(super) fn map(page: usize, backing: usize, rights: Rights) {
    assert!(page < PAGES);
    let base = page_address(backing) as u64 | 0x743;
    let descriptor = match rights {
        NoAccess => 0,
        ReadWrite => base,
        ReadOnly => base | (1 << 7),
        Uncached => base | (2 << 2),
    };
    // SAFETY: EL1 owns this leaf. Break before make and invalidate the EL0
    // address on every core before installing the new physical mapping.
    unsafe {
        let slot = &raw mut L3.0[page];
        ptr::write_volatile(slot, 0);
        asm!("dsb ishst", "tlbi vaae1is, {}", "dsb ish", "isb",
            in(reg) user_page(page) >> 12, options(nostack));
        ptr::write_volatile(slot, descriptor);
        asm!("dsb ishst", "isb", options(nostack));
    }
}

// SAFETY: The primary invokes this once with translation still off.
#[unsafe(no_mangle)]
extern "C" fn build_tables() {
    // SAFETY: The aligned, zeroed tables belong to this CPU until mmu_on.
    unsafe {
        L0.0[0] = (&raw mut L1) as u64 | 3;
        L1.0[0] = (&raw mut L2) as u64 | 3;
        L1.0[1] = 0x4000_0000 | 0x701 | (1 << 54);
        L2.0[0x0900_0000 >> 21] = 0x0900_0000 | 0x405 | (3 << 53);
        L2.0[USER as usize >> 21] = (&raw mut L3) as u64 | 3;
    }
}

// SAFETY: emulation_entry.S invokes this per CPU after building the tables.
#[unsafe(no_mangle)]
extern "C" fn mmu_on() {
    let control = (5u64 << 32) | (1 << 37) | (1 << 23) | 0x3510;
    // SAFETY: The identity mappings keep EL1 and UART live. The virt guest
    // uses 4 KiB pages, a 48-bit TTBR0 and top-byte ignore.
    unsafe {
        asm!(".arch_extension pan", "msr mair_el1, {attrs}", "msr tcr_el1, {control}",
             "msr ttbr0_el1, {root}", "isb", "tlbi vmalle1", "dsb nsh", "isb",
             "mrs x9, sctlr_el1", "orr x9, x9, {enable}", "bic x9, x9, #(1 << 23)",
             "msr sctlr_el1, x9", "isb", "msr pan, #1",
             attrs = in(reg) 0x4400ffu64, control = in(reg) control, root = in(reg) &raw mut L0,
             enable = in(reg) 0x1005u64, out("x9") _, options(nostack));
    }
}

pub(super) fn at_el0(address: u64, write: bool) -> u64 {
    let par: u64;
    // SAFETY: As in saved_state.h, mask IRQ and FIQ across AT and the
    // PAR_EL1 read, preserving the previous DAIF on both paths.
    unsafe {
        asm!("mrs {saved}, daif", "msr daifset, #3", "cbz {write:w}, 2f",
             "at s1e0w, {address}", "b 3f", "2: at s1e0r, {address}", "3: isb",
             "mrs {par}, par_el1", "msr daif, {saved}", saved = out(reg) _,
             write = in(reg) u32::from(write), address = in(reg) address,
             par = out(reg) par, options(nostack));
    }
    par
}

/// # Safety
/// This fixture identity-maps all EL1 RAM.
pub(crate) unsafe fn xnu_phystokv(pa: u64) -> u64 {
    pa
}

/// # Safety
/// The instruction address must fit one mapped page on a successful AT.
pub(crate) unsafe fn xnu_copyin(user: u64, word: &mut u32, bytes: u64) -> i32 {
    let par = at_el0(user, false);
    if par & 1 != 0 {
        return 14;
    }
    let source = (par & 0xffff_ffff_f000) | (user & 4095);
    assert!(bytes == 4);
    // SAFETY: The successful AT names the physical alias of one guest word.
    unsafe { *word = ptr::read_unaligned(source as *const u32) }
    0
}

/// # Safety
/// The current CPU has an installed fixture thread. Neither pointer is read.
pub(crate) unsafe fn xnu_alignment_fault(_: *mut Context, _: *mut i32) -> i32 {
    current().passed_on.fetch_add(1, Relaxed);
    -1
}

/// # Safety
/// The faulting CPU owns the current guest invocation and its result slot.
pub(crate) unsafe fn xnu_user_abort(
    _: *mut Context,
    esr: u64,
    address: u64,
    status: u32,
    protection: u32,
) {
    abort(esr, address, status, protection);
}

pub(super) fn handle(frame: &mut Frame, esr: u32) -> i32 {
    // SAFETY: The checked frame includes initialized NEON storage. This
    // CPU's EL1 thread and direct-map bindings are live through dispatch.
    unsafe { entry::handle(ptr::from_mut(frame).cast(), esr) as i32 }
}

pub(super) fn alignment_fault(frame: &mut Frame) -> i32 {
    let mut unused = 0;
    // SAFETY: Same exclusive frame, with PAN set and recovery vectors live.
    unsafe { user_access::alignment_fault(ptr::from_mut(frame).cast(), &mut unused) }
}

pub(super) fn enter_user(frame: &mut Frame) {
    // SAFETY: The caller selects one of the EL0 programs in this fixture.
    // run_user copies the frame onto the current CPU's exception stack,
    // restores the caller registers and copies it back after the final trap.
    unsafe { run_user(frame) }
}

fn attach(cpu: usize) {
    // SAFETY: Each CPU installs its own live, aligned thread exactly once.
    unsafe { asm!("msr tpidr_el1, {}", "isb", in(reg) &THREADS[cpu], options(nostack)) }
}

pub(super) fn current() -> &'static Thread {
    let thread: *const Thread;
    // SAFETY: attach installed this CPU's permanent thread before any EL0
    // transition. Shared fields that may change are atomic.
    unsafe {
        asm!("mrs {}, tpidr_el1", out(reg) thread, options(nostack));
        &*thread
    }
}

fn syndrome() -> (u64, u64) {
    let esr;
    let far;
    // SAFETY: Exception vectors enter with the fault registers live at EL1.
    unsafe {
        asm!("mrs {}, esr_el1", "mrs {}, far_el1", out(reg) esr, out(reg) far, options(nostack))
    }
    (esr, far)
}

pub(super) fn pan() -> bool {
    let value: u64;
    // SAFETY: PAN is available at EL1 on the Cortex-A76.
    unsafe { asm!(".arch_extension pan", "mrs {}, pan", out(reg) value, options(nostack)) }
    value != 0
}

pub(super) fn wait() {
    // SAFETY: The YIELD hint preserves memory and registers.
    unsafe { asm!("yield", options(nostack)) }
}

pub(super) fn start(cpu: usize) -> u64 {
    let result: u64;
    // SAFETY: PSCI CPU_ON receives one of the three secondary CPU IDs and
    // the physical entry that sets up the corresponding stack and vectors.
    unsafe {
        asm!("hvc #0", inout("x0") 0xc400_0003u64 => result, in("x1") cpu,
            in("x2") other_start as *const (), in("x3") cpu, clobber_abi("C"));
    }
    result
}

pub(super) fn kernel_fault(code: u64, recover: u64) -> u64 {
    let result: u64;
    // SAFETY: The four dispatch probes pass the status in X3 and exception
    // table entry in X27. The three assembly continuations only change X0.
    unsafe {
        asm!("bl platform_kernel_fault", in("x3") code, in("x27") recover,
            out("x0") result, out("x30") _);
    }
    result
}

pub(super) fn vector(
    add: bool,
    size: u32,
    d: &mut [u64; 2],
    n: &[u64; 2],
    m: &[u64; 2],
    fpcr: u32,
) -> u32 {
    assert!((1..=3).contains(&size));
    // SAFETY: The table accepts FMLA and FADD for these three precisions.
    // The three snapshots are live, and FP trap enables have been removed.
    unsafe { vector_run(u32::from(add), size, d, n, m, fpcr) }
}

// SAFETY: The assembly wrapper invokes this with the original arguments
// saved on its stack and PAN set for the page-table change.
#[unsafe(no_mangle)]
extern "C" fn before_swap() {
    change_before_swap();
}

// SAFETY: The test vector grants exclusive access to its initialized frame.
// A nonzero return requests the assembly-only restoration of the caller SP.
#[unsafe(no_mangle)]
extern "C" fn user_exception(frame: &mut Frame) -> u64 {
    let (esr, far) = syndrome();
    exception(frame, esr, far);
    if current().outcome.load(Relaxed) == RUNNING {
        0
    } else {
        current().resume_sp.load(Relaxed)
    }
}

#[repr(C)]
struct Registers {
    x: [u64; 31],
    elr: u64,
}
const _: () = assert!(offset_of!(Registers, elr) == 248);

// SAFETY: from_el1 supplies the exclusive GPR save area starting at SP+8.
#[unsafe(no_mangle)]
extern "C" fn kernel_exception(registers: &mut Registers) {
    let (esr, far) = syndrome();
    let start = (&raw const user_access_start) as u64;
    let end = (&raw const user_access_end) as u64;
    if esr >> 26 != 0x25 || !(start..end).contains(&registers.elr) {
        check(false, "exception at EL1");
        idle();
    }
    FAULTS_INSIDE.fetch_add(1, Relaxed);
    if (4..16).contains(&(esr & 63)) && vm_fault(far, esr & 64 != 0) {
        return;
    }
    registers.x[0] = 14;
    registers.elr = (&raw const recovery) as u64;
}

// SAFETY: The primary assembly entry has installed the vectors and MMU.
#[unsafe(no_mangle)]
extern "C" fn test() {
    attach(0);
    primary();
}

// SAFETY: PSCI starts each secondary once with its own stack and CPU ID.
#[unsafe(no_mangle)]
extern "C" fn other_cpu(cpu: usize) -> ! {
    attach(cpu);
    workers::other_cpu(cpu)
}
