//! Command and partial-completion cases from tests/drivers/block_host_test.cpp at 3248f95e.
use super::{Query, buffered, direct, geometry, issue};
use core::cell::Cell;

#[test]
fn commands() {
    let start = (1u64 << 40) + 32;
    for sector in [512, 1024, 2048, 4096] {
        for shift in 0..=11 {
            let cap = 1 << shift;
            for n in 0..257 {
                let mut completed = 0;
                let progress = issue(start, n, sector, cap, |chunk| {
                    assert_eq!(chunk.lba, start + completed);
                    assert_eq!(chunk.offset, completed * u64::from(sector));
                    assert!(chunk.blocks != 0 && chunk.blocks <= cap);
                    assert!(u64::from(chunk.blocks) <= n - completed);
                    assert!(chunk.blocks == cap || u64::from(chunk.blocks) == n - completed);
                    assert_eq!(chunk.bytes, u64::from(chunk.blocks) * u64::from(sector));
                    completed += u64::from(chunk.blocks);
                    true
                });
                assert!(progress.complete);
                assert_eq!(progress.bytes, n * u64::from(sector));
                assert_eq!(completed, n);
            }
        }
    }
    let large = issue(start, (1 << 32) + 1, 4096, 65536, |chunk| {
        assert_eq!(chunk.offset, (chunk.lba - start) * 4096);
        true
    });
    assert!(large.complete);
    assert_eq!(large.bytes, (1 << 44) + 4096);
    assert!(!issue(0, 1, 512, 0, |_| true).complete);
}

#[test]
fn failure() {
    for case in 0..16 {
        let write = case & 1 != 0;
        let copy_error = case & 2 != 0;
        let fail = case / 4;
        let calls = Cell::new(0);
        let action = |copying| {
            let call = calls.get();
            assert_eq!(copying, call % 2 == u64::from(!write));
            calls.set(call + 1);
            copying != copy_error || call / 2 != fail
        };
        let progress = issue(3, 29, 512, 8, |chunk| {
            buffered(
                chunk,
                write,
                |offset, bytes| {
                    assert_eq!(offset, chunk.offset);
                    assert_eq!(bytes, chunk.bytes);
                    let i = calls.get() / 2;
                    assert_eq!(offset, i * 4096);
                    assert_eq!(bytes, if i == 3 { 5 } else { 8 } * 512);
                    action(true)
                },
                |device_chunk| {
                    assert_eq!(device_chunk.lba, chunk.lba);
                    assert_eq!(device_chunk.blocks, chunk.blocks);
                    let i = calls.get() / 2;
                    assert_eq!(chunk.lba, 3 + i * 8);
                    assert_eq!(chunk.blocks, if i == 3 { 5 } else { 8 });
                    action(false)
                },
            )
        });
        assert!(!progress.complete);
        assert_eq!(progress.bytes, fail * 4096);
        assert_eq!(
            calls.get(),
            fail * 2 + if copy_error == write { 1 } else { 2 }
        );
    }
}

// The two card::Capacity cases in tests/drivers/partition_host_test.cpp.
#[test]
fn transfer_capacities() {
    for bytes in [512 * 1024, 64 * 1024] {
        let mut next = 0;
        let progress = issue(0, 16384, 512, bytes / 512, |chunk| {
            assert_eq!(chunk.lba, next);
            assert!(chunk.bytes <= u64::from(bytes));
            next += u64::from(chunk.blocks);
            true
        });
        assert!(progress.complete);
        assert_eq!(next, 16384);
        assert_eq!(progress.bytes, 8 * 1024 * 1024);
    }
}

// request_host_test.cpp::addresses. The native fixture still exercises
// getPhysicalSegment on whole, split, clipped and nested descriptors.
#[test]
fn addresses() {
    let base = 0x4000_0000;
    for start in base..base + 4096 {
        for bytes in [512, 4096, 512 * 1024] {
            let shares_line = start % 64 != 0 || (start + bytes) % 64 != 0;
            assert_eq!(direct(start, false), !shares_line);
        }
        assert_eq!(direct(start, true), start % 4 == 0);
    }
}

// media_host_test.cpp::check also checks the adapter's output pointers,
// flags and callbacks for each combination of attached, present and cache.
#[test]
fn media_geometry() {
    let sector = 4096;
    for attached in [false, true] {
        for blocks in [0, 0x1_0000_0001] {
            let capacity = geometry(blocks, sector, attached, Query::Capacity);
            let size = geometry(blocks, sector, attached, Query::Sector);
            let last = geometry(blocks, sector, attached, Query::LastBlock);
            assert_eq!(capacity.valid, attached);
            assert_eq!(size.valid, attached);
            assert_eq!(last.valid, attached && blocks != 0);
            if attached {
                assert_eq!(capacity.value, blocks * u64::from(sector));
                assert_eq!(size.value, u64::from(sector));
                if blocks != 0 {
                    assert_eq!(last.value, 0x1_0000_0000);
                }
            }
        }
    }
}
