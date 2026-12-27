//! Rate-limited console reports and the lab HVC class counters. Record
//! exception kinds and public function IDs only, never addresses or arguments.

#![forbid(unsafe_code)]

use crate::entry::{Cpu, TrapFrame};
use crate::firmware::should_report;
use crate::hardware::nonzero_frequency;
use crate::resident::{BREADCRUMB, CPU_COUNT, EL0_TIER1, EL0_UNHANDLED, HVC, SYSREG};
use core::sync::atomic::{AtomicU16, AtomicU32, AtomicU64, Ordering::Relaxed};

pub enum Diagnostic {
    RegisterAccess,
    Service,
    Translation,
    Unhandled,
}

pub fn report(cpu: &Cpu, kind: Diagnostic) -> bool {
    static COUNTS: [[AtomicU16; 4]; CPU_COUNT] =
        [const { [const { AtomicU16::new(0) }; 4] }; CPU_COUNT];
    let count = &COUNTS[cpu.index()][kind as usize];
    let previous = count.load(Relaxed);
    let mut seen = previous;
    let selected = should_report(&mut seen);
    if seen != previous {
        count.store(seen, Relaxed);
    }
    selected
}

// Each CPU is its row's sole writer. Other CPUs can sample individual
// fields without taking a lock or requiring a coherent multiword snapshot.
struct Counts {
    entries: AtomicU32,
    helper5: AtomicU32,
    helper4: AtomicU32,
    other_cpu: AtomicU32,
    sysreg: AtomicU32,
    shim: AtomicU32,
    ticks: AtomicU64,
}

static COUNTS: [Counts; CPU_COUNT] = [const {
    Counts {
        entries: AtomicU32::new(0),
        helper5: AtomicU32::new(0),
        helper4: AtomicU32::new(0),
        other_cpu: AtomicU32::new(0),
        sysreg: AtomicU32::new(0),
        shim: AtomicU32::new(0),
        ticks: AtomicU64::new(0),
    }
}; CPU_COUNT];
static UNTIL: AtomicU64 = AtomicU64::new(0);

fn increment(count: &AtomicU32) -> u32 {
    let value = count.load(Relaxed).wrapping_add(1);
    count.store(value, Relaxed);
    value
}

// CPU service classes follow XNU osfmk/arm64/hv_hvc.h. Time one call in
// 64 in class 5 on this CPU during the hour after the first count request.
pub fn sample(index: usize, begin: u64, exception: u32, function: u64) -> bool {
    if begin >= UNTIL.load(Relaxed) {
        return false;
    }
    let counts = &COUNTS[index];
    increment(&counts.entries);
    match exception {
        SYSREG => increment(&counts.sysreg),
        HVC => match function {
            0xc100_0005 => return increment(&counts.helper5) & 63 == 0,
            0xc100_0004 => increment(&counts.helper4),
            EL0_TIER1 | EL0_UNHANDLED | BREADCRUMB => increment(&counts.shim),
            _ if function >> 16 == 0xc100 => increment(&counts.other_cpu),
            _ => return false,
        },
        _ => return false,
    };
    false
}

pub fn finish(index: usize, elapsed: u64) {
    let ticks = &COUNTS[index].ticks;
    ticks.store(ticks.load(Relaxed).wrapping_add(elapsed), Relaxed);
}

pub fn snapshot(cpu: &Cpu, frame: &mut TrapFrame) {
    let frequency = cpu.frequency();
    if UNTIL.load(Relaxed) == 0 {
        let until = cpu.counter().wrapping_add(frequency.wrapping_mul(3600));
        UNTIL.store(until, Relaxed);
    }
    // The public reply packs seven 32-bit fields per CPU into x0..x13.
    for (index, counts) in COUNTS.iter().enumerate() {
        let micros =
            counts.ticks.load(Relaxed).wrapping_mul(1_000_000) / nonzero_frequency(frequency);
        let values = [
            counts.entries.load(Relaxed),
            counts.helper5.load(Relaxed),
            counts.helper4.load(Relaxed),
            counts.other_cpu.load(Relaxed),
            counts.sysreg.load(Relaxed),
            counts.shim.load(Relaxed),
            micros as u32,
        ];
        for (field, value) in values.into_iter().enumerate() {
            let slot = 7 * index + field;
            let word = &mut frame.x[slot / 2];
            if slot & 1 == 0 {
                *word = u64::from(value);
            } else {
                *word |= u64::from(value) << 32;
            }
        }
    }
}
