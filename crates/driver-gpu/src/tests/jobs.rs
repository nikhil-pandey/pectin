//! Job and buffer callbacks from tests/drivers/gpu_host_test.cpp at d41d0f87.
#![forbid(unsafe_code)]

use crate::ffi::prepare_fixture_job;
use crate::submission::{ScreenBuffer, buffer_reply, can_publish, job_reply};
use core::cell::Cell;

const BAD_ARGUMENT: u32 = 0xe000_02c2;
const NO_MEMORY: u32 = 0xe000_02bd;
const NOT_FOUND: u32 = 0xe000_02f0;

struct Reply {
    words: [u64; 4],
    present: bool,
    count: u32,
}

impl Reply {
    fn submit<const N: usize>(
        &mut self,
        input: Option<&[u8]>,
        owner: usize,
        queued: bool,
        run: impl FnOnce(&[u8; N], usize) -> (u32, u64),
    ) -> u32 {
        let output = self.present && self.count != 0;
        let mut copy = [0; N];
        if !prepare_fixture_job(input, &mut copy, queued, output) {
            return BAD_ARGUMENT;
        }
        let (result, value) = run(&copy, owner);
        job_reply(
            queued,
            result,
            value,
            &mut self.count,
            output.then_some(|word| self.words[0] = word),
        ) as u32
    }

    fn publish(&mut self, failure: u32, acquire: impl FnOnce() -> Option<ScreenBuffer>) -> u32 {
        if !can_publish(if self.present { self.count } else { 0 }) {
            return BAD_ARGUMENT;
        }
        buffer_reply(
            acquire().as_ref(),
            failure as i32,
            &mut self.count,
            |words| {
                self.words[..3].copy_from_slice(&words);
            },
        ) as u32
    }
}

pub(super) fn replies() {
    // Offset both wire records by one byte, as in the native IOKit request.
    #[repr(align(8))]
    struct Storage([u8; 314]);
    let mut storage = Storage([0; 314]);
    let input = &mut storage.0[1..];
    let calls = Cell::new(0);
    let finished = Cell::new(true);
    let queued = Cell::new(0);
    let sync = |job: &[u8; 180], owner| {
        assert_eq!(owner, 71);
        assert_eq!(&job[176..180], &54u32.to_ne_bytes()); // post_sync_handles[3]
        calls.set(calls.get() + 1);
        (u32::from(finished.get()), 41)
    };
    let enqueue = |job: &[u8; 312], owner| {
        assert_eq!(owner, 93);
        assert_eq!(&job[308..312], &25u32.to_ne_bytes()); // bo_handles[63]
        calls.set(calls.get() + 1);
        (queued.get(), 0x1_0000_0005)
    };
    let mut reply = Reply {
        words: [99, 98, 97, 96],
        present: false,
        count: 0,
    };
    input[176..180].copy_from_slice(&54u32.to_ne_bytes());
    assert_eq!(reply.submit(None, 71, false, sync), BAD_ARGUMENT);
    assert_eq!(
        reply.submit(Some(&input[..179]), 71, false, sync),
        BAD_ARGUMENT
    );
    assert_eq!(calls.get(), 0);
    let batch = Some(&input[..180]);
    assert_eq!(reply.submit(batch, 71, false, sync), 0);
    assert_eq!(calls.get(), 1);
    reply.present = true;
    reply.count = 4;
    finished.set(false);
    assert_eq!(reply.submit(batch, 71, false, sync), 0xe000_02ca);
    assert_eq!((calls.get(), reply.words[0], reply.count), (2, 99, 4));
    finished.set(true);
    assert_eq!(reply.submit(batch, 71, false, sync), 0);
    assert_eq!((calls.get(), reply.words[0], reply.count), (3, 41, 1));

    input.fill(0);
    input[308..312].copy_from_slice(&25u32.to_ne_bytes());
    assert_eq!(
        reply.submit(Some(&input[..311]), 93, true, enqueue),
        BAD_ARGUMENT
    );
    let transfer = Some(&input[..313]);
    reply.count = 0;
    assert_eq!(reply.submit(transfer, 93, true, enqueue), BAD_ARGUMENT);
    reply.count = 4;
    reply.present = false;
    assert_eq!(reply.submit(transfer, 93, true, enqueue), BAD_ARGUMENT);
    assert_eq!(calls.get(), 3);
    reply.present = true;
    for (result, code) in [
        (2, 0xe000_02e2),
        (3, 0xe000_02d5),
        (4, 0xe000_02d8),
        (1, BAD_ARGUMENT),
    ] {
        queued.set(result);
        assert_eq!(reply.submit(transfer, 93, true, enqueue), code);
        assert_eq!((reply.words[0], reply.count), (41, 4));
    }
    queued.set(0);
    assert_eq!(reply.submit(transfer, 93, true, enqueue), 0);
    assert_eq!(calls.get(), 8);
    assert_eq!(
        (reply.words[0], reply.words[1], reply.count),
        (0x1_0000_0005, 98, 1)
    );

    let allocations = Cell::new(0);
    let acquire = || {
        allocations.set(allocations.get() + 1);
        (allocations.get() > 1).then_some(ScreenBuffer {
            handle: 1,
            gpu_va: 2,
            aligned_size: 0x1_0000_0000,
        })
    };
    assert_eq!(reply.publish(NO_MEMORY, acquire), BAD_ARGUMENT);
    assert_eq!(allocations.get(), 0);
    reply.count = 4;
    assert_eq!(reply.publish(NO_MEMORY, acquire), NO_MEMORY);
    assert_eq!((reply.count, reply.words[0]), (4, 0x1_0000_0005));
    assert_eq!(reply.publish(NOT_FOUND, acquire), 0);
    assert_eq!(reply.count, 3);
    assert_eq!(reply.words, [1, 2, 0x1_0000_0000, 96]);
}
