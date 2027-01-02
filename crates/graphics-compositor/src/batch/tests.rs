//! Batch dependencies and sync history from tests/graphics/batch_parity.c at 3af8a84c.
use super::{Batch, Content, SurfaceRef, SyncHistory, lets_pass};
use core::cell::Cell;
use std::collections::BTreeMap;

#[test]
fn dependencies_and_job_queries() {
    let values = [(0, 0), (1, 0), (1, 2), (3, 2), (4, 0), (5, 6)]
        .map(|(handle, surface_id)| SurfaceRef { handle, surface_id });
    // Aliases in the input table. Entries 1 and 2 share a handle, while
    // entries 2 and 3 share an IOSurface. Aliasing is not transitive.
    let aliases = [0b000001, 0b000110, 0b001110, 0b001100, 0b010000, 0b100000];
    for (i, target) in values.into_iter().enumerate() {
        let matches = |index| aliases[i] & (1_u32 << index) != 0;
        for (j, dst) in values.into_iter().enumerate() {
            assert_eq!(target.aliases(dst), matches(j));
            let query_job = !matches(j) && j != 0 && j != 4;
            for k in 0..216 {
                let indices = [k % 6, k / 6 % 6, k / 36];
                let reads = indices.map(|index| values[index]);
                for mode in 0..16 {
                    let count = mode & 3;
                    let hazard = mode & 4 != 0;
                    let untouched = mode & 8 != 0;
                    let query_area = query_job && !hazard && count > 0 && matches(indices[0]);
                    let later_alias = indices[..count].iter().skip(1).any(|&index| matches(index));
                    let expected =
                        query_job && !hazard && (!query_area || untouched) && !later_alias;
                    let calls = Cell::new(0);
                    let got = lets_pass(
                        target,
                        4,
                        dst,
                        &reads[..count],
                        || {
                            calls.set(calls.get() + 1);
                            hazard && dst.handle != 0
                        },
                        || {
                            calls.set(calls.get() + 2);
                            untouched
                        },
                    );
                    assert_eq!(got, expected);
                    assert_eq!(
                        calls.get(),
                        u32::from(query_job) + 2 * u32::from(query_area)
                    );
                }
            }
        }
    }
}

#[test]
fn parking_limits() {
    for bits in 0..256 {
        for size in [0, 524287, 524288, 524289, u64::MAX] {
            for delta in [0, 1] {
                let state = Batch {
                    parked: bits & 1 != 0,
                    active: bits & 2 != 0,
                    draws: bits & 4 != 0,
                    failed: bits & 8 != 0,
                    second_store: bits & 16 != 0,
                    copy: bits & 32 != 0,
                    large_cache: bits & 64 != 0,
                    large_upload: bits & 128 != 0,
                };
                let expected = bits == 0b110 && size >= 524288 && delta == 0;
                assert_eq!(state.can_park(size, size / 4 + delta), expected);
            }
        }
    }
}

impl SyncHistory {
    pub(crate) fn empty() -> Self {
        Self {
            entries: [Content {
                handle: 0,
                va: 0,
                generation: 0,
            }; 64],
            next: 0,
        }
    }

    pub(crate) fn check(&self, entries: &[(u32, u32, u64); 64], next: usize) {
        assert_eq!(self.next as usize, next);
        for (entry, &want) in self.entries.iter().zip(entries) {
            assert_eq!((entry.handle, entry.va, entry.generation), want);
        }
    }
}

#[test]
fn synchronized_sources() {
    let mut history = SyncHistory::empty();
    // The first insertion for a (handle, address) pair chooses its slot.
    // Updating the generation must not move it to the end of the queue.
    let mut slots = BTreeMap::new();
    let mut entries = [(0, 0, 0); 64];
    let mut inserted = 0;
    for round in 0..128 {
        let generation = u64::from(round) + 1;
        let address = |handle| 16 * (handle + round / 8);
        for i in 0..40 {
            let handle = (round * 11 + i) % 95;
            let va = address(handle);
            let content = Content {
                handle,
                va,
                generation: if i % 11 == 0 { 0 } else { generation },
            };
            history.record(content, i % 13 == 0, 7);
            if matches!(handle, 0 | 7) || i % 11 == 0 || i % 13 == 0 {
                continue;
            }
            let key = (handle, va);
            let index = if let Some(&index) = slots.get(&key) {
                index
            } else {
                let index = inserted % 64;
                let (old, offset, _) = entries[index];
                slots.remove(&(old, offset));
                slots.insert(key, index);
                inserted += 1;
                index
            };
            entries[index] = (handle, va, generation);
        }
        history.check(&entries, inserted % 64);
        for handle in 0..95 {
            let va = address(handle);
            let content = Content {
                handle,
                va,
                generation,
            };
            let current = slots
                .get(&(handle, va))
                .is_some_and(|&slot| entries[slot].2 == generation);
            assert_eq!(history.contains(content), current);
        }
    }
}
