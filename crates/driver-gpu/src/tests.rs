//! Memory, queue and recovery cases from tests/drivers/gpu_host_test.cpp at ed9a47f7.
#![forbid(unsafe_code)]

mod allocation;
mod diagnostics;

use crate::ffi::write_fixture_page;
use crate::memory::{self, Bounds, BufferUse, PageRange, PhysicalRun, TOKENS, populate, resolve};
use crate::queue::{
    Batch, Counters, Exception, History, MAX_BUFFERS, Outcome, Overlap, Work, disjoint, room,
};
use crate::recovery::{
    MappingChanges, Overflow, Readiness, Recovery, Reserve, State, finish_writes, retry_due,
    transition,
};
use crate::submission::Commands;

#[test]
fn page_table() {
    const SPAN: PageRange = PageRange { first: 1, end: 4 };
    const LIMIT: u64 = 1 << 36;
    const EMPTY: [u32; 5] = [99, 0, 0, 0, 77];

    // The native workload at 9fbac7e7 used the same volatile stores for
    // descriptor runs, reverse rollback, the scratch guard and teardown.
    fn install(table: &mut [u32; 5], length: u64, next: impl FnMut(u64) -> PhysicalRun) -> bool {
        populate(SPAN, length, next, |page, value| {
            write_fixture_page(table, page, value)
        })
    }

    fn clear(table: &mut [u32; 5]) {
        memory::clear(1, 3, |page, value| write_fixture_page(table, page, value));
    }

    let mut table = EMPTY;
    for (range, length) in [
        (SPAN, 0),
        (SPAN, 12_289),
        (PageRange::default(), 4096),
        (SPAN, u64::MAX),
    ] {
        assert!(!populate(
            range,
            length,
            |_| unreachable!(),
            |_, _| unreachable!()
        ));
    }
    let run = |address, bytes| PhysicalRun { address, bytes };
    assert_eq!(table, EMPTY);
    for split in 1..=4096 {
        assert!(install(&mut table, 8193, |offset| {
            if offset == 0 {
                run(0x4000, split)
            } else if offset == split {
                run(0x4000 + split, 8192 - split)
            } else {
                assert_eq!(offset, 8192);
                run(LIMIT - 4096, 4096)
            }
        }));
        assert_eq!(&table[1..4], &[0x3000_0004, 0x3000_0005, 0x30ff_ffff]);
        clear(&mut table);
        assert_eq!(table, EMPTY);
    }
    for (address, bytes) in [
        (0, 4096),
        (0x8000, 0),
        (0x8001, 16),
        (LIMIT, 4096),
        (LIMIT - 4096, 4097),
    ] {
        assert!(!install(&mut table, 8193, |offset| {
            if offset == 0 {
                run(4096, 4096)
            } else {
                run(address, bytes)
            }
        }));
        assert_eq!(table, EMPTY);
    }
    assert!(!install(&mut table, 4096, |offset| {
        run(if offset == 0 { 0x10000 } else { 0x20800 }, 2048)
    }));
    assert_eq!(table, EMPTY);
    assert!(memory::install(
        SPAN,
        6144,
        0x0600_1000,
        |offset| run(if offset == 0 { 0x1000 } else { 0x8000 }, 4096),
        |page, value| {
            if page == 3 {
                assert_eq!(table, [99, 0x3000_0001, 0x3000_0008, 0, 77]);
            }
            write_fixture_page(&mut table, page, value);
        },
    ));
    assert_eq!(table, [99, 0x3000_0001, 0x3000_0008, 0x1000_6001, 77]);
    clear(&mut table);
    assert_eq!(table, EMPTY);
}

#[test]
fn addresses() {
    // The first 19-page request occupies two 64 KiB groups. The next
    // allocation uses the last slot, encoded as 8192 in the native index.
    let a = 0x0100_0000u64;
    let b = a + 2 * 65536;
    let mut entries = [0; TOKENS];
    let first = (a >> 16) as usize;
    entries[first..first + 3].copy_from_slice(&[1, 1, 8192]);
    let find = |address, bytes| {
        resolve(&entries, 8192, address, bytes, |slot| {
            let (base, size) = match slot {
                0 => (a, 73729),
                8191 => (b, 65536),
                _ => unreachable!(),
            };
            Bounds {
                size,
                base: base as u32,
                used: true,
            }
        })
    };
    assert_eq!(find(a, 73729), Some(0));
    assert_eq!(find(a + 65535, 2), Some(0));
    assert_eq!(find(a + 73728, 1), Some(0));
    assert_eq!(find(a + 73728, 2), None);
    assert_eq!(find(a + 73729, 1), None);
    assert_eq!(find(b - 1, 1), None);
    assert_eq!(find(b, 65536), Some(8191));
    assert_eq!(find(b, 65537), None);

    // Zero-length and 64-bit ranges cannot use a nonempty 32-bit command.
    assert_eq!(find(0, 1), None);
    assert_eq!(find(a, 0), None);
    assert_eq!(find(a, u64::MAX), None);
    assert_eq!(find(u64::from(u32::MAX), 2), None);
    assert_eq!(find(u64::MAX, 2), None);
    assert_eq!(find((1 << 32) + a, 1), None);

    // Only slot zero belongs to client 1. A render-only job ignores the tile span.
    let valid = |[bin, bin_end, render, render_end, tiles, bytes, state]: [u32; 7]| {
        let commands = Commands {
            bin,
            bin_end,
            render,
            render_end,
            tiles,
            bytes,
            state,
        };
        commands.spans(|address, length| find(u64::from(address), u64::from(length)) == Some(0))
    };
    let a = a as u32;
    let b = b as u32;
    assert!(valid([a, a + 256, a + 256, a + 272, a + 65536, 8193, 0]));
    assert!(!valid([a, a + 1, 0, 0, b, 1, 0]));
    assert!(valid([0, 0, a, a + 1, b, 1, 0]));
    assert!(!valid([a, a + 1, b, b + 1, 0, 0, 0]));
    assert!(!valid([a, a - 1, 0, 0, 0, 0, 0]));
    assert!(!valid([a, a, a, a, 0, 0, 0]));
    allocation::address_reuse(&mut entries);
}

#[test]
fn releases() {
    const EMPTY: BufferUse = BufferUse {
        users: 0,
        released: false,
    };
    let mut idle = EMPTY;
    assert!(!idle.released);
    assert!(idle.release());
    assert!(idle.released);

    let mut busy = EMPTY;
    assert!(busy.pin() && busy.pin());
    assert!(!busy.release() && busy.released);
    assert!(!busy.unpin());
    assert!(busy.unpin());
    assert_eq!(busy.users, 0);

    let mut kept = EMPTY;
    assert!(kept.pin() && !kept.unpin());
    assert_eq!(kept.users, 0);
    for _ in 0..255 {
        assert!(kept.pin());
    }
    assert!(!kept.pin());
    assert_eq!(kept.users, 255);
}

#[test]
fn queue_room() {
    assert!(room(256, 0, false));
    assert!(room(256 + 63, 63, false));
    assert!(!room(64, 64, false));
    assert!(!room(256 + 64, 64, false));
    assert!(room(64, 64, true));
    assert!(room(255 + 64, 64, true));
    assert!(!room(256, 0, true));
}

#[test]
fn independence() {
    // The production pairing decision rejects empty and oversized handle lists.
    const N: usize = MAX_BUFFERS as usize;
    let mut a: [u32; N] = core::array::from_fn(|i| i as u32 + 1);
    let b: [u32; N] = core::array::from_fn(|i| MAX_BUFFERS + i as u32 + 1);
    let commands = Commands {
        bin: 0,
        bin_end: 0,
        render: 0,
        render_end: 0,
        tiles: 0,
        bytes: 0,
        state: 0,
    };
    let pair = |a: &[u32; N], na, b: &[u32; N], nb| {
        let render = Work {
            commands: Some(&commands),
            handles: a,
            owner: 1,
            count: na,
            private_memory: true,
            compute: false,
            cancelled: false,
            cache_sync: false,
        };
        let compute = Work {
            commands: None,
            handles: b,
            count: nb,
            compute: true,
            ..render
        };
        matches!(render.overlap(&compute), Overlap::Compute)
    };
    let n = MAX_BUFFERS;
    assert!(!pair(&a, 0, &b, n));
    assert!(!pair(&a, n, &b, 0));
    assert!(!pair(&a, n + 1, &b, n));
    assert!(!pair(&a, n, &b, n + 1));
    assert!(pair(&a, n, &b, n));
    assert!(disjoint(&a, &b));
    a[0] = b[N - 1];
    assert!(!pair(&a, n, &b, n));
    assert!(!pair(&b, n, &a, n));
    assert!(pair(&a, n, &b, n - 1));
    assert!(!disjoint(&a, &b));
    assert!(!disjoint(&b, &a));
    assert!(disjoint(&a, &b[..N - 1]));
    a[N - 1] = b[0];
    assert!(!pair(&a, n, &b, 1));
    assert!(!disjoint(&a, &b[..1]));
}

#[test]
fn completions() {
    use Outcome::*;
    // JobFault values from drivers/gpu/jobs.h.
    const NONE: u8 = 0;
    const TIMEOUT: u8 = 1;
    const PAGE: u8 = 2;
    const OTHER: u8 = 4;

    let mut history = History {
        completed: 0,
        expired_through: 0,
        next: 0,
    };
    let mut entries = [Exception {
        sequence: 0,
        outcome: Pending,
        fault: NONE,
    }; 3];
    // CompletionHistory used an unpaired completion and queried each
    // sequence as its own fault source. Keep the full production route.
    let retire =
        |history: &mut History, entries: &mut [Exception], sequence, ok, cancelled, fault| {
            let job = Batch {
                sequence,
                partner: 0,
                paired: false,
                ok,
                cancelled,
                fault,
            };
            let mut counters = Counters {
                last_failed: 0,
                failed_jobs: 0,
                paired: 0,
            };
            history.finish(entries, &job, &mut counters);
        };
    let result = |history: &History, entries: &[Exception], sequence| {
        history.snapshot(entries, sequence, sequence)
    };
    assert!(matches!(result(&history, &entries, 0).outcome, Succeeded));
    assert!(matches!(result(&history, &entries, 1).outcome, Pending));
    retire(&mut history, &mut entries, 1, false, false, OTHER);
    retire(&mut history, &mut entries, 2, false, false, OTHER);
    retire(&mut history, &mut entries, 3, true, true, OTHER);
    for i in 4..1000 {
        retire(&mut history, &mut entries, i, true, false, OTHER);
    }
    assert!(matches!(result(&history, &entries, 1).outcome, Failed));
    assert!(matches!(result(&history, &entries, 2).outcome, Failed));
    assert!(matches!(result(&history, &entries, 3).outcome, Cancelled));
    assert!(matches!(result(&history, &entries, 4).outcome, Succeeded));
    assert!(matches!(result(&history, &entries, 1000).outcome, Pending));
    retire(&mut history, &mut entries, 1000, false, false, OTHER);
    assert!(matches!(result(&history, &entries, 1).outcome, Expired));
    assert!(matches!(result(&history, &entries, 2).outcome, Failed));
    assert!(matches!(result(&history, &entries, 3).outcome, Cancelled));
    assert!(matches!(result(&history, &entries, 999).outcome, Succeeded));
    assert!(matches!(result(&history, &entries, 1000).outcome, Failed));

    retire(&mut history, &mut entries, 1001, false, false, TIMEOUT);
    retire(&mut history, &mut entries, 1002, false, false, PAGE);
    retire(&mut history, &mut entries, 1003, false, true, TIMEOUT);
    assert_eq!(result(&history, &entries, 1001).fault, TIMEOUT);
    assert_eq!(result(&history, &entries, 1002).fault, PAGE);
    assert!(matches!(
        result(&history, &entries, 1003).outcome,
        Cancelled
    ));
    for i in [1003, 1000, 999, 1004, 0] {
        assert_eq!(result(&history, &entries, i).fault, NONE);
    }
    retire(&mut history, &mut entries, 1004, false, false, OTHER);
    assert_eq!(result(&history, &entries, 1004).fault, OTHER);
}

#[test]
fn coherency() {
    // Publication during a flush must survive the successful return.
    let changes = MappingChanges::default();
    let attempts = core::cell::Cell::new(0);
    let fail = || {
        attempts.set(attempts.get() + 1);
        false
    };
    assert!(changes.synchronize(false, fail));
    assert_eq!(attempts.get(), 0);
    changes.publish();
    changes.publish();
    assert!(!changes.synchronize(false, fail) && !changes.idle());
    assert_eq!(attempts.get(), 1);
    assert!(changes.synchronize(false, || {
        changes.publish();
        true
    }));
    assert!(!changes.idle());
    assert!(changes.synchronize(false, || true) && changes.idle());
    assert!(!changes.synchronize(true, fail) && !changes.idle());
    assert_eq!(attempts.get(), 2);

    for fail_at in 0..3 {
        let mut calls = 0;
        let clean = finish_writes(|value, busy| {
            let expected = if calls == 0 { (256, 256) } else { (5, 1) };
            assert_eq!((value, busy), expected);
            calls += 1;
            calls - 1 != fail_at
        });
        assert_eq!(clean, fail_at == 2);
        assert_eq!(calls, if fail_at == 0 { 1 } else { 2 });
    }
}

#[test]
fn recovery() {
    use core::cell::Cell;
    use core::sync::atomic::Ordering;

    let mut waits = 0;
    let attempt = |offset, command, stalled: bool, waits: &mut u32| {
        let issued = Cell::new(None);
        let mut reads = 0;
        transition(
            offset,
            |reg, value| {
                assert_eq!((reg, value), (offset, command));
                issued.set(Some((reg, value)));
            },
            |reg| {
                assert_eq!(issued.get(), Some((reg, command)));
                assert_eq!(reg, offset);
                reads += 1;
                if stalled || reads == 1 {
                    0xfa
                } else if reads == 2 {
                    0xfb
                } else {
                    0xf0
                }
            },
            |us| {
                assert_eq!(us, 1);
                *waits += 1;
            },
        )
    };
    assert!(attempt(0x400, 1 << 29, false, &mut waits));
    assert_eq!(waits, 2);

    // Preserve the attempt and restore counts from gpu_host_test.cpp at 77bd9176.
    let state = Recovery::default();
    let changes = MappingChanges::default();
    let attempts = Cell::new(0);
    let restores = Cell::new(0);
    let retry = |now, stalled, mmu, waits: &mut u32| {
        attempts.set(attempts.get() + 1);
        let reset = attempt(0, 4, stalled, waits);
        assert_ne!(reset, stalled);
        state.finish(
            reset,
            &changes,
            || restores.set(restores.get() + 1),
            || mmu,
            || now,
        )
    };
    let ready = |now, mmu, waits: &mut u32| match state.readiness(|| now) {
        Readiness::Ready => true,
        Readiness::Blocked => false,
        Readiness::Retry => retry(now, false, mmu, waits),
    };
    let mut now = 15;
    assert!(ready(now, false, &mut waits));
    assert_eq!(attempts.get(), 0);
    assert!(!retry(now, true, false, &mut waits));
    assert!(state.unavailable.load(Ordering::Acquire));
    assert_eq!(restores.get(), 0);
    assert_eq!(waits, 100_002);
    let stalled = now;
    now += 999_999;
    assert!(!retry_due(now, stalled));
    assert!(!ready(now, false, &mut waits));
    assert_eq!(attempts.get(), 1);
    now += 1;
    assert!(retry_due(now, stalled));
    assert!(!ready(now, false, &mut waits));
    assert_eq!(restores.get(), 1);
    assert_eq!(state.failed.load(Ordering::Relaxed), 2);
    let failed_restore = now;
    assert!(!retry_due(now, failed_restore));
    assert!(!ready(now, true, &mut waits));
    assert_eq!(attempts.get(), 2);
    now += 1_000_000;
    assert!(retry_due(now, failed_restore));
    assert!(ready(now, true, &mut waits));
    assert!(!state.unavailable.load(Ordering::Acquire));
    assert_eq!(state.completed.load(Ordering::Relaxed), 1);
    assert!(ready(now, true, &mut waits));
    assert_eq!((attempts.get(), restores.get()), (3, 2));
}

#[test]
fn tile_retirement() {
    const EMPTY: Overflow = Overflow {
        handles: [0; 4],
        count: 0,
        borrowed: false,
    };
    let mut pool = Reserve {
        state: State::Free,
        address: 0,
        bytes: 0,
    };
    let mut first = EMPTY;
    let mut second = EMPTY;
    assert!(!first.borrow(&mut pool));
    pool.address = 4096;
    pool.bytes = 2 * 1024 * 1024;
    assert!(first.borrow(&mut pool));
    assert!(!first.borrow(&mut pool) && !second.borrow(&mut pool));
    first.handles = [10, 11, 12, 13];
    first.count = 4;
    assert_eq!(first.count + u32::from(first.borrowed), 5);
    let retire = |job: &mut Overflow, pool: &mut Reserve, idle, freed: &mut u32| {
        let retired = job.retire(pool, idle);
        if retired.release != 0 {
            assert_eq!(retired.release, 4);
            assert_eq!(job.handles, [10, 11, 12, 13]);
            *freed += retired.release;
        }
        retired.retained
    };
    let mut freed = 0;
    assert_eq!(retire(&mut first, &mut pool, true, &mut freed), 0);
    assert_eq!(freed, 4);
    assert_eq!(first.handles, [10, 11, 12, 13]);
    assert!(first.count == 0 && !first.borrowed);
    assert!(second.borrow(&mut pool));
    assert_eq!(retire(&mut first, &mut pool, true, &mut freed), 0);
    assert!(!first.borrow(&mut pool));
    second.handles[0] = 82;
    second.count = 1;
    assert_eq!(retire(&mut second, &mut pool, false, &mut freed), 1);
    assert!(second.count == 0 && !second.borrowed);
    assert_eq!(retire(&mut second, &mut pool, true, &mut freed), 0);
    assert_eq!(freed, 4);
    assert!(pool.state == State::Quarantined && !first.borrow(&mut pool));
}
