//! Publication, sequence lookup and waits from flight_parity.c at ac4c0415.
use super::{Buffer, Flight, Foreign, Publication, Queue, Slots, Timing, Wait};
use crate::storage::Handle;
use core::ptr::NonNull;
use std::vec::Vec;

impl Queue {
    pub(crate) fn empty(slots: Slots) -> Self {
        Self {
            slots,
            pending: [false; 24],
            cache_readers: [false; 24],
            jobs: Default::default(),
        }
    }

    #[cfg(native_compositor_unit)]
    pub(crate) fn set_producer(&mut self, slot: usize, handle: u32) {
        self.jobs[slot].target.handle = handle;
    }

    pub(crate) fn sequence(&mut self, index: usize) -> &mut u64 {
        &mut self.jobs[index].sequence
    }
}

// The expected queue keeps only the step that last wrote each slot, even
// after its wait, and walks a list with the parked slot removed.
struct Expected {
    parked: i32,
    rotation: Vec<i32>,
    submitted: usize,
    history: [Option<u32>; 24],
    pending: [bool; 24],
    map: Handle,
}

impl Expected {
    fn indices(&self) -> Slots {
        let current = self.submitted % self.rotation.len();
        let next = (current + 1) % self.rotation.len();
        let last = if self.submitted == 0 {
            0
        } else {
            self.rotation[(self.submitted - 1) % self.rotation.len()]
        };
        Slots::indices(
            self.rotation[current],
            self.rotation[next],
            last,
            self.parked,
        )
    }

    fn snapshot(&self, slot: usize) -> Flight {
        let Some(step) = self.history[slot] else {
            return Flight::default();
        };
        // Source i has (i+1)*1023 bytes, hence i whole KiB. Every fifth
        // source has unknown size. The target never counts toward the total.
        let textures = step % 41;
        let texture_kib = (0..textures)
            .filter(|i| i % 5 != 0 && *i != step % 40)
            .sum();
        Flight {
            target: Buffer::flight_target(step, self.map),
            sequence: 0x1_0000_0000 + u64::from(step),
            submitted: 1000 * u64::from(step),
            draws: step + 1,
            width: 1024 + step,
            height: 768 - step,
            ops: 1 << (step % 32),
            textures,
            texture_kib,
            upload_kib: step + 1,
            // The high 2^32 KiB disappear on narrowing. The low 1023*step
            // bytes always fall just short of step full KiB for step > 0.
            sync_kib: step.saturating_sub(1),
            post: step & 2 != 0,
            user_sync: step & 4 != 0,
        }
    }

    fn check(&self, queue: &Queue) {
        let slots = self.indices();
        assert_eq!(queue.slots, slots);
        assert_eq!(queue.pending, self.pending);
        let last = slots.last as usize;
        for flags in 0..4 {
            let sequence = if flags == 0 && self.pending[last] {
                0x1_0000_0000 + u64::from(self.history[last].unwrap())
            } else {
                0
            };
            assert_eq!(queue.latest(flags & 1 != 0, flags & 2 != 0), sequence);
        }
        for i in 0..24 {
            let reading = self.pending[i] && self.history[i].unwrap() & 8 != 0;
            assert_eq!(queue.cache_readers[i], reading);
            assert_eq!(
                queue.jobs[i],
                self.snapshot(i),
                "parked {}, slot {i}",
                self.parked
            );
        }
    }

    fn wait(&mut self, queue: &mut Queue, index: i32) {
        let i = index as usize;
        let expected = if core::mem::take(&mut self.pending[i]) {
            match self.history[i].unwrap() % 4 {
                0 | 1 => Wait::Sequence,
                2 => Wait::CacheSync,
                _ => Wait::SkipSync,
            }
        } else {
            Wait::Idle
        };
        assert_eq!(queue.start_wait(index), expected);
    }
}

#[test]
fn queue_rotation_publication_and_completion() {
    let mut memory = [0u8; 256];
    let map = Some(NonNull::from(&mut memory).cast());
    for parked in -1..24 {
        let mut expected = Expected {
            parked,
            rotation: (0..24).filter(|&index| index != parked).collect(),
            submitted: 0,
            history: [None; 24],
            pending: [false; 24],
            map,
        };
        let mut queue = Queue {
            slots: expected.indices(),
            pending: [false; 24],
            cache_readers: [false; 24],
            jobs: core::array::from_fn(|_| Flight::default()),
        };
        for step in 0..96 {
            let slot = expected.indices().current;
            assert_ne!(slot, parked);
            expected.wait(&mut queue, slot);
            assert_eq!(queue.start_wait(slot), Wait::Idle);
            expected.check(&queue);

            let target = Buffer::flight_target(step, map);
            let sources = Foreign::flight_sources(step % 41);
            let job = Publication {
                sequence: 0x1_0000_0000 + u64::from(step),
                submitted: 1000 * u64::from(step),
                sync_bytes: 0x400_0000_0000 + 1023 * u64::from(step),
                draws: step + 1,
                width: 1024 + step,
                height: 768 - step,
                ops: 1 << (step % 32),
                small: 511,
                large: step * 1024 + 513,
                post: step & 2 != 0,
                user_sync: step & 4 != 0,
                big: step & 8 != 0,
            };
            assert_eq!(queue.publish(target, &sources, job), slot);
            expected.history[slot as usize] = Some(step);
            expected.pending[slot as usize] = true;
            expected.submitted += 1;
            expected.check(&queue);
            if step % 7 == 0 {
                expected.wait(&mut queue, slot);
                expected.check(&queue);
            }
        }
        for i in 0..24 {
            expected.wait(&mut queue, i);
            expected.check(&queue);
        }
    }
}

#[test]
fn submission_and_wait_time_wrap() {
    let times = Timing {
        total: 0,
        submission: 0,
        wait: 0,
        batches: 0,
    }
    .elapsed(1, 23, false)
    .elapsed(95, 157, true)
    .elapsed(u64::MAX - 2, 1, false);
    assert_eq!(
        (times.total, times.submission, times.wait, times.batches),
        (88, 26, 62, 2)
    );
}
