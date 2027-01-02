//! Three EL0 programs run alongside the primary CPU's page-table changes.
#![forbid(unsafe_code)]

use super::*;
use core::sync::atomic::Ordering::{Acquire, SeqCst};

const TIMES: u64 = 8000;
static PHASE: AtomicU32 = AtomicU32::new(0);
static FINISHED: AtomicU32 = AtomicU32::new(0);

struct Job {
    pc: AtomicU64,
    address: AtomicU64,
    errors: AtomicU64,
}

static JOBS: [Job; CPUS] = [const {
    Job {
        pc: AtomicU64::new(0),
        address: AtomicU64::new(0),
        errors: AtomicU64::new(0),
    }
}; CPUS];

pub(super) fn other_cpu(cpu: usize) -> ! {
    let job = &JOBS[cpu];
    let mut seen = 0;
    loop {
        while PHASE.load(Acquire) == seen {
            wait();
        }
        seen += 1;
        let pc = job.pc.load(Relaxed);
        if pc == 0 {
            continue;
        }
        let mut frame = Frame {
            flavor: 0x15,
            pc,
            ..Frame::default()
        };
        frame.x[0] = job.address.load(Relaxed);
        frame.x[2] = TIMES;
        current().wait_for_page.store(1, Relaxed);
        let errors = if run(&mut frame) == DONE {
            frame.x[7]
        } else {
            u64::MAX
        };
        job.errors.store(errors, Relaxed);
        current().wait_for_page.store(0, Relaxed);
        FINISHED.fetch_add(1, SeqCst);
    }
}

fn working(workers: u32) -> bool {
    FINISHED.load(Acquire) != workers
}

fn take_page_away(rng: &mut Random, workers: u32) {
    let mut turn = 0u32;
    while working(workers) {
        map(DATA, DATA, if turn & 1 != 0 { ReadOnly } else { NoAccess });
        let before = native::observed();
        for _ in 0..50 {
            wait();
        }
        check(
            native::observed() == before,
            "store to a page that was taken away",
        );
        map(DATA, DATA, ReadWrite);
        while native::observed() == before && working(workers) {
            wait();
        }
        for _ in 0..(rng.next() & 63) {
            wait();
        }
        turn = turn.wrapping_add(1);
    }
}

fn run_jobs(rng: &mut Random, take_away: bool, commands: [(u64, u64); CPUS - 1]) {
    let mut workers = 0;
    for (slot, (pc, address)) in JOBS[1..].iter().zip(commands) {
        slot.pc.store(pc, Relaxed);
        slot.address.store(address, Relaxed);
        slot.errors.store(0, Relaxed);
        workers += u32::from(pc != 0);
    }
    FINISHED.store(0, SeqCst);
    PHASE.fetch_add(1, SeqCst);
    if take_away {
        take_page_away(rng, workers);
    }
    while working(workers) {
        wait();
    }
    check(
        JOBS[1..].iter().all(|job| job.errors.load(Relaxed) == 0),
        "torn value or stopped program",
    );
}

pub(super) fn check_threads(rng: &mut Random) {
    let data = user_page(DATA);
    let read_only = user_page(READ_ONLY_DATA);
    let [add, byte_add, store, load] = native::install_programs();
    for take_away in [false, true] {
        for at in [1, 4, 7] {
            reset_pages(ReadWrite, Refuse);
            native::write(DATA, 0, &[0; 64]);
            run_jobs(
                rng,
                take_away,
                [(add, data + at), (add, data + at), (byte_add, data + 15)],
            );
            let sum = u64::from_le_bytes(native::read(DATA, at as usize));
            check(sum as u32 == 2 * TIMES as u32, "lost addition");
            check(
                native::read::<1>(DATA, 15)[0] == TIMES as u8,
                "lost addition next to it",
            );
        }
        for at in [1, 3, 5, 7] {
            reset_pages(ReadWrite, Refuse);
            native::write(DATA, 0, &[0; 64]);
            run_jobs(
                rng,
                take_away,
                [
                    (store, data + at),
                    (load, data + at),
                    (load, read_only + at),
                ],
            );
        }
    }
    check(
        FAULTS_INSIDE.load(Relaxed) != 0,
        "no page changed during an access",
    );
}
