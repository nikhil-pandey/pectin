//! Page arena and submission cases from tests/drivers/gpu_host_test.cpp at ed9a47f7.
#![forbid(unsafe_code)]

use crate::memory::{Arena, PageRange};
use crate::submission::{Mapping, completion, conversion, mapping, submit_valid};

const BASE: u32 = 4096;
const LIMIT: u32 = (1 << 20) - 16;

// The native arena lends only the initialized prefix of the hole table.
struct Pages<const CAPACITY: usize> {
    arena: Arena,
    holes: [PageRange; CAPACITY],
}

impl<const CAPACITY: usize> Pages<CAPACITY> {
    fn new() -> Self {
        Self {
            arena: Arena {
                used: 0,
                frontier: BASE,
                lost: 0,
            },
            holes: [PageRange::default(); CAPACITY],
        }
    }

    fn take(&mut self, count: u32) -> PageRange {
        let used = self.arena.used as usize;
        self.arena.take(&mut self.holes[..used], count, LIMIT)
    }

    fn give(&mut self, range: PageRange) {
        let used = self.arena.used as usize;
        if let Some(hole) = self
            .arena
            .give(&mut self.holes[..used], range, CAPACITY as u32)
        {
            self.holes[self.arena.used as usize - 1] = hole;
        }
    }
}

#[test]
fn pages() {
    let mut table = Pages::<512>::new();
    assert_eq!(table.take(0).first, 0);
    assert_eq!(table.take(u32::MAX).first, 0);
    let a = table.take(1);
    let b = table.take(31);
    let c = table.take(15);
    let d = table.take(17);
    assert_eq!((a.first, a.end - a.first), (4096, 16));
    assert_eq!((b.first, b.end - b.first), (a.end, 32));
    table.give(c);
    table.give(a);
    assert_eq!(table.take(7).first, c.first);
    table.give(c);
    table.give(b);
    assert_eq!(table.arena.used, 1);
    assert_eq!((table.holes[0].first, table.holes[0].end), (a.first, c.end));
    let low = table.take(18);
    assert_eq!((low.first, table.holes[0].first), (a.first, low.end));
    table.give(d);
    assert_eq!((table.arena.used, table.arena.frontier), (0, low.end));
    table.give(low);
    assert_eq!(table.arena.frontier, BASE);
    assert_eq!(table.take(LIMIT - BASE).first, 0);
    let full = table.take(LIMIT - BASE - 16);
    assert_ne!(full.first, 0);
    assert_eq!(table.take(1).first, 0);
    table.give(full);
    assert_eq!(table.arena.frontier, BASE);

    // Releasing every other buffer of a busy desktop leaves 600 holes.
    fn churn<const CAPACITY: usize>() -> Arena {
        let mut table = Pages::<CAPACITY>::new();
        let live: [PageRange; 1200] = core::array::from_fn(|i| table.take(16 + 16 * i as u32 % 48));
        for &range in live.iter().step_by(2) {
            table.give(range);
        }
        table.arena
    }
    let small = churn::<512>();
    assert!(small.used == 512 && small.lost != 0);
    let enough = churn::<8192>();
    assert!(enough.used == 600 && enough.lost == 0);
}

#[test]
fn displays() {
    // Physical addresses and aligned sizes reflect the native map callback.
    use Mapping::{Invalid, Map, Reuse};
    assert!(matches!(mapping(0, 1, 0, 0, 0), Invalid));
    assert!(matches!(mapping(1, 0, 0, 0, 0), Invalid));
    assert!(matches!(mapping(1, 12, 0, 0, 0), Map));
    assert!(matches!(mapping(1, 4096, 1, 1, 4096), Reuse));
    assert!(matches!(mapping(2, 4097, 0, 0, 0), Map));
    assert!(matches!(mapping(9, 8, 1, 1, 4096), Map));
    // Mapping address 9 failed. The old front buffer is still available.
    assert!(matches!(mapping(1, 8, 1, 1, 4096), Reuse));
    assert!(matches!(mapping(1, 4097, 1, 1, 4096), Map));
    assert!(matches!(mapping(3, 8, 1, 4, 8192), Map));

    // Native code checks source identity, ownership and slot order.
    assert!(!conversion(63, 256, 16, 4));
    assert!(!conversion(64, 255, 16, 4));
    assert!(conversion(64, 256, 16, 4));
    assert!(!conversion(64, 256, u32::MAX, u32::MAX));
}

#[test]
fn jobs() {
    // PectinClBatch and PectinQueuedTfu wire sizes from drivers/gpu/jobs.h.
    const BATCH: u64 = 180;
    const QUEUED: u64 = 312;
    assert!(!submit_valid(false, BATCH, BATCH, false, false));
    assert!(!submit_valid(true, BATCH - 1, BATCH, false, false));
    assert!(submit_valid(true, BATCH, BATCH, false, false));
    assert!(submit_valid(true, BATCH, BATCH, false, true));
    assert!(!submit_valid(true, QUEUED - 1, QUEUED, true, true));
    assert!(!submit_valid(true, QUEUED + 1, QUEUED, true, false));
    assert!(submit_valid(true, QUEUED + 1, QUEUED, true, true));

    // V2Result values and their independent IOReturn codes.
    assert_eq!(completion(2) as u32, 0xe000_02e2);
    assert_eq!(completion(3) as u32, 0xe000_02d5);
    assert_eq!(completion(4) as u32, 0xe000_02d8);
    assert_eq!(completion(1) as u32, 0xe000_02c2);
    assert_eq!(completion(0), 0);
}
