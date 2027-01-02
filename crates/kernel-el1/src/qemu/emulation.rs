//! EL0 unaligned atomics and runs of complex instructions under QEMU.
//! Ported from tests/cpu/emulation.c at e89d05e4, from Project Malum (Cam396).
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.
use super::console::{idle, print};
use super::{Frame, HANDLED, Random};
use Action::{CopyOnWrite, PageIn, Refuse};
use Rights::{NoAccess, ReadOnly, ReadWrite, Uncached};
use core::mem::offset_of;
use core::sync::atomic::Ordering::Relaxed;
use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64};
use native::{current, map, wait};

mod complex;
mod forms;
mod native;
mod workers;

pub(crate) use native::{xnu_alignment_fault, xnu_copyin, xnu_phystokv, xnu_user_abort};
pub(crate) static GPHYS_BASE: u64 = 0;
pub(crate) static REAL_PHYS_SIZE: u64 = u64::MAX;
pub(crate) static mut KEPT_SITES: *mut u64 = core::ptr::null_mut();

const PAGE: usize = 4096;
const USER: u64 = 0x1000_0000;
const SVC: u32 = 0xd400_0001;
const CODE: usize = 0;
const DATA: usize = 1;
const NEXT: usize = 2;
const READ_ONLY_DATA: usize = 3;
const CODE_END: usize = 4;
const PAGES: usize = 8;
const COPY: usize = PAGES;
const CPUS: usize = 4;
const DATA_ABORT: i32 = 2;
const ALIGNMENT_FAULT: u64 = 0x21;

#[derive(Clone, Copy)]
enum Rights {
    NoAccess,
    ReadWrite,
    ReadOnly,
    Uncached,
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum Action {
    Refuse,
    PageIn,
    CopyOnWrite,
}

const DONE: u64 = 0;
const SEGV: u64 = 1;
const BUS: u64 = 2;
const ILL: u64 = 3;
const BROKEN: u64 = 4;
const RUNNING: u64 = u64::MAX;

// Every CPU owns its thread, including during nested faults. No exclusive
// Rust borrow of the record may span an exception or an EL0 transition.
#[repr(C)]
struct Thread {
    resume_sp: AtomicU64,
    outcome: AtomicU64,
    far: AtomicU64,
    passed_on: AtomicU64,
    wait_for_page: AtomicU64,
    gap: [u64; 31],
    translated: AtomicU64,
    gap2: [u64; 41],
    bound: AtomicU64,
    gap3: [u64; 8],
}

const _: () = {
    assert!(offset_of!(Thread, resume_sp) == 0);
    assert!(offset_of!(Thread, translated) == 0x120);
    assert!(offset_of!(Thread, bound) == 0x270);
};

static THREADS: [Thread; CPUS] = [const {
    Thread {
        resume_sp: AtomicU64::new(0),
        outcome: AtomicU64::new(0),
        far: AtomicU64::new(0),
        passed_on: AtomicU64::new(0),
        wait_for_page: AtomicU64::new(0),
        gap: [0; 31],
        translated: AtomicU64::new(0),
        gap2: [0; 41],
        bound: AtomicU64::new(0),
        gap3: [0; 8],
    }
}; CPUS];

static ON_FAULT: [AtomicU8; PAGES] = [const { AtomicU8::new(Refuse as u8) }; PAGES];
static FAILURES: AtomicU32 = AtomicU32::new(0);
static FAULTS_INSIDE: AtomicU32 = AtomicU32::new(0);
static RACE: AtomicU8 = AtomicU8::new(0);

fn check(passed: bool, what: &str) {
    // The runner reads just the first line, even if later checks also fail.
    if !passed && FAILURES.fetch_add(1, Relaxed) == 0 {
        print("FAIL ");
        print(what);
        print("\n");
    }
}

const fn user_page(page: usize) -> u64 {
    USER + (page * PAGE) as u64
}

fn reset_pages(rights: Rights, action: Action) {
    for (page, fault) in ON_FAULT.iter().enumerate().skip(DATA) {
        fault.store(if page == DATA { action } else { Refuse } as u8, Relaxed);
        map(page, page, if page == DATA { rights } else { ReadWrite });
    }
    map(READ_ONLY_DATA, DATA, ReadOnly);
}

// 0 is disarmed. The other three cases change Data once, immediately
// before user_swap, while the assembly wrapper has restored PAN.
fn change_before_swap() {
    let race = RACE.load(Relaxed);
    if race == 0 {
        return;
    }
    RACE.store(0, Relaxed);
    let (rights, action) = match race {
        1 => (NoAccess, Refuse),
        2 => (ReadOnly, Refuse),
        _ => (ReadOnly, CopyOnWrite),
    };
    ON_FAULT[DATA].store(action as u8, Relaxed);
    map(DATA, DATA, rights);
}

fn vm_fault(far: u64, write: bool) -> bool {
    let page = (far.wrapping_sub(USER) as usize) / PAGE;
    let Some(fault) = ON_FAULT.get(page) else {
        return false;
    };
    if current().wait_for_page.load(Relaxed) != 0 {
        // The primary CPU takes the page away and brings it back.
        while native::at_el0(far, write) & 1 != 0 {
            wait();
        }
        return true;
    }
    let action = fault.load(Relaxed);
    if action == PageIn as u8 {
        map(page, page, ReadWrite);
    } else if action == CopyOnWrite as u8 && write {
        native::copy_page(page);
        map(page, COPY, ReadWrite);
    } else {
        return false;
    }
    fault.store(Refuse as u8, Relaxed);
    true
}

fn finish(outcome: u64, far: u64) {
    current().outcome.store(outcome, Relaxed);
    current().far.store(far, Relaxed);
}

fn abort(esr: u64, address: u64, status: u32, protection: u32) {
    if esr >> 26 != 0x24
        || esr & 63 != u64::from(status)
        || protection != if esr & 64 != 0 { 3 } else { 1 }
    {
        finish(BROKEN, 1);
    } else if !vm_fault(address, protection == 3) {
        finish(SEGV, address);
    }
}

fn exception(frame: &mut Frame, mut esr: u64, mut far: u64) {
    if esr >> 26 == 0x15 {
        return finish(DONE, 0);
    }
    if esr >> 26 == 0 {
        match native::handle(frame, esr as u32) {
            HANDLED => return,
            DATA_ABORT => {
                esr = frame.esr.into();
                far = frame.far;
            }
            _ => return finish(ILL, frame.pc),
        }
    }
    if esr >> 26 != 0x24 {
        return finish(BROKEN, 2);
    }
    if esr & 63 != ALIGNMENT_FAULT {
        return abort(
            esr,
            far,
            (esr & 63) as u32,
            if esr & 64 != 0 { 3 } else { 1 },
        );
    }
    let result = native::alignment_fault(frame);
    // An unrecoverable user abort ends the run. Return through Rust before
    // asking the exception vector to switch back to the saved caller stack.
    if current().outcome.load(Relaxed) != RUNNING {
        return;
    }
    if !native::pan() {
        finish(BROKEN, 3);
    } else if result != 0 {
        finish(BUS, far);
    }
}

fn run(frame: &mut Frame) -> u64 {
    current().outcome.store(RUNNING, Relaxed);
    native::enter_user(frame);
    current().outcome.load(Relaxed)
}

impl Random {
    fn frame(&mut self) -> Frame {
        Frame {
            flavor: 0x15,
            x: core::array::from_fn(|_| self.next()),
            sp: user_page(NEXT),
            cpsr: (self.next() as u32 & 15) << 28,
            pc: USER,
            ..Frame::default()
        }
    }
}

fn primary() {
    let mut rng = Random::new();
    map(CODE, CODE, ReadOnly);
    reset_pages(ReadWrite, Refuse);
    forms::check_all(&mut rng);
    check(
        native::kernel_fault(0x30, 1) == 1
            && native::kernel_fault(7, 0) == 1
            && native::kernel_fault(0x35, 1) == 2
            && native::kernel_fault(0x35, 0) == 3,
        "fault codes of the kernel",
    );
    reset_pages(ReadWrite, Refuse);
    complex::check_runs(&mut rng);
    for cpu in 1..CPUS {
        check(native::start(cpu) == 0, "CPU_ON");
    }
    workers::check_threads(&mut rng);
    if FAILURES.load(Relaxed) == 0 {
        print("PASS unaligned atomics and runs of complex instructions\n");
    }
}
