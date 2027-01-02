//! Command, completion and physical page cases from tests/drivers/nvme_host_test.cpp at 6c7d2658.
#![forbid(unsafe_code)]

mod controller;

use crate::controller::{fatal, settled, shut_down, shutdown, shutdown_ms};
use crate::host_memory::{plan, usable};
use crate::io;
use crate::pages::{LIST_CAPACITY, PAGE_SIZE, Pages, second, uses_list};
use crate::queue::{CacheRequest, Clock, Command, Outcome, decode_status, doorbell, lost_queue};

#[test]
fn commands() {
    let page = 0x1122_3344_5566_7000;
    let list = 0x8910_1112_1314_5000;
    let read = Command::transfer(false, 0x0123_4567_89ab_cdef, 65536, page, list);
    assert_eq!(
        read.word,
        [
            2,
            1,
            0,
            0,
            0,
            0,
            0x5566_7000,
            0x1122_3344,
            0x1314_5000,
            0x8910_1112,
            0x89ab_cdef,
            0x0123_4567,
            65535,
            0,
            0,
            0,
        ]
    );
    let write = Command::transfer(true, 7, 1, page, 0);
    assert_eq!(write.word[0], 1);
    assert_eq!(write.word[1], 1);
    assert_eq!(write.word[12], 0);

    let completion = Command::create(false, 64, page);
    let submission = Command::create(true, 64, list);
    assert_eq!(completion.word[0], 5);
    assert_eq!(completion.word[10], 0x003f_0001);
    assert_eq!(completion.word[11], 3);
    assert_eq!(submission.word[0], 1);
    assert_eq!(submission.word[10], completion.word[10]);
    assert_eq!(submission.word[11], 0x0001_0001);
    assert_eq!(&Command::request_pair().word[10..12], &[7, 0]);
    assert_eq!(doorbell(0, false, 4), 0x1000);
    assert_eq!(doorbell(0, true, 4), 0x1004);
    assert_eq!(doorbell(1, false, 16), 0x1020);
    assert_eq!(doorbell(1, true, 16), 0x1030);

    let health = Command::health(page);
    assert_eq!(health.word[1], u32::MAX);
    assert_eq!(health.word[10], 0x007f_0002);
    let controller = Command::identify(false, page);
    let namespace = Command::identify(true, page);
    assert_eq!(controller.word[1], 0);
    assert_eq!(controller.word[10], 1);
    assert_eq!(namespace.word[1], 1);
    assert_eq!(namespace.word[10], 0);
    assert_eq!(&Command::flush().word[..2], &[0, 1]);
    let trim = Command::deallocate(page, 1);
    assert_eq!(trim.word[0], 9);
    assert_eq!(&trim.word[10..12], &[0, 4]);
    deallocate(page);

    // The host_memory_buffer and features cases from nvme_host_test.cpp.
    host_memory_buffer();
    let enable = Command::host_memory(3, 32768, 0x1122_3344_5566_7010, 3);
    assert_eq!(
        enable.word,
        [
            9,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0x0d,
            3,
            32768,
            0x5566_7010,
            0x1122_3344,
            3,
        ]
    );
    // The comparison used static assertions. Keep the runtime workload too.
    const fn features() {
        assert!(shutdown(0x0046_0001) == 0x0046_4001);
        assert!(shutdown(0x0046_c001) == 0x0046_4001);
        assert!(!shut_down(1) && !shut_down(5) && shut_down(9) && !shut_down(13));
        let cache = Command::write_cache(true);
        assert!(cache.word[0] == 9 && cache.word[10] == 6 && cache.word[11] == 1);
        assert!(Command::write_cache(false).word[11] == 0);
        let get = Command::write_cache_state();
        assert!(get.word[0] == 10 && get.word[10] == 6);
        assert!(shutdown_ms(0) == 5000);
        assert!(shutdown_ms(8_000_001) == 8001);
        assert!(shutdown_ms(90_000_000) == 60000);
    }
    const { features() }
    features();
    let enable = CacheRequest::Enable.command();
    assert_eq!(
        (enable.word[0], enable.word[10], enable.word[11]),
        (9, 6, 1)
    );
    assert_eq!(CacheRequest::Disable.command().word[11], 0);
    let get = CacheRequest::Read.command();
    assert_eq!((get.word[0], get.word[10]), (10, 6));
}

// The one-range Unmap from nvme_host_test.cpp at bd8b3bac. Capture the
// private command as the queue stores it and remove only the assigned tag.
fn deallocate(page: u64) {
    use crate::trim::{self, Extent, Range};
    use controller::FixtureClock;
    use core::cell::Cell;

    #[derive(Clone, Copy)]
    struct Capture<'a> {
        physical: u64,
        command: &'a Cell<[u32; 16]>,
    }

    impl trim::Device for Capture<'_> {
        type Queue = Self;

        fn publish(&self, _: &[Range]) -> Option<(Self::Queue, u64)> {
            Some((*self, self.physical))
        }

        fn release(&self, _: Self::Queue, _: bool) {}
    }

    impl io::Port for Capture<'_> {
        fn claim(&self, _: bool) -> Option<u32> {
            Some(0)
        }

        fn begin(&self) -> io::Submission {
            io::Submission {
                depth: 64,
                stride: 4,
                id: 1,
                generation: 0,
                tail: 0,
                interrupts: true,
                online: true,
            }
        }

        fn store(&self, _: u32, _: u16, _: u16, command: &Command) {
            let mut word = command.word;
            word[0] &= 0xffff;
            self.command.set(word);
        }

        fn ring(&self, _: u32, _: bool) {}

        fn deadline(&self) -> u64 {
            FixtureClock.deadline(io::TIMEOUT_US)
        }

        fn wait(&self, _: u32, deadline: u64) -> Outcome {
            FixtureClock
                .wait_until(deadline, |_| Some(Outcome::Success))
                .unwrap_or(Outcome::Timeout)
        }

        fn release(&self, _: u32, _: Outcome) {}
        fn record(&self, _: bool) {}
    }

    let capture = Capture {
        physical: page,
        command: &Cell::new([0; 16]),
    };
    let extent = Extent {
        start: 0,
        blocks: 1,
    };
    assert!(trim::unmap(&[extent], 1, &capture));
    let word = capture.command.get();
    assert_eq!((word[0], word[10], word[11]), (9, 0, 4));
}

// Existing allocation limits from host_memory_buffer in nvme_host_test.cpp.
fn host_memory_buffer() {
    const MIB: u64 = 1 << 20;
    const CAP: u64 = 128 * MIB;
    let p = plan(69836, 0, 0, 0, CAP);
    assert_eq!((p.target, p.minimum, p.entries), (128 * MIB, 0, 256));
    assert_eq!((p.largest, p.smallest), (4 * MIB, 8192));
    assert!(usable(4096, p.minimum) && !usable(0, p.minimum));
    let p = plan(512, 256, 0, 0, CAP);
    assert_eq!((p.target, p.minimum, p.largest), (2 * MIB, MIB, 2 * MIB));
    assert!(!usable(MIB - 4096, p.minimum) && usable(MIB, p.minimum));
    let p = plan(16384, 0, 512, 8, CAP);
    assert_eq!((p.smallest, p.largest, p.entries), (2 * MIB, 4 * MIB, 8));
    let p = plan(16384, 0, 2048, 0, CAP);
    assert_eq!((p.smallest, p.largest), (8 * MIB, 8 * MIB));
    assert_eq!(plan(0, 0, 0, 0, CAP).target, 0);
    assert_eq!(plan(69836, 0, 0, 0, 0).target, 0);
    assert_eq!(plan(69836, 65536, 0, 0, CAP).target, 0);
    assert_eq!(plan(4, 0, 8, 0, CAP).target, 0);
    assert_eq!(plan(69836, 0, 0, 0, 64 * MIB + 100).target, 64 * MIB);
}

#[test]
fn controller_and_completion_status() {
    controller::wrap(32);
    controller::wrap(64);
    for value in 0..4096 {
        let cap = crate::controller::timing((value << 24) | 0x00ff_ffff, value >> 8);
        assert_eq!(cap.stride, 4 << (value >> 8));
        let ticks = value & 255;
        assert_eq!(cap.timeout_ms, if ticks == 0 { 5000 } else { ticks * 500 });
        assert_eq!(fatal(value), value & 2 != 0);
        assert_eq!(settled(value, false), value & 1 == 0);
        assert_eq!(settled(value, true), value & 1 != 0 && value & 2 == 0);
    }

    for status in 0..=u16::MAX {
        let code = (status >> 1) & 255;
        let kind = (status >> 9) & 7;
        let expected = if code == 0 && kind == 0 {
            Outcome::Success
        } else if status >> 15 != 0 {
            Outcome::NoRetry
        } else {
            Outcome::DeviceError
        };
        assert!(decode_status(status) == expected, "status {status:#06x}");
    }
}

#[test]
fn mapping() {
    const EMPTY: Pages = Pages {
        first: 0,
        count: 0,
        valid: false,
    };

    fn append(pages: &mut Pages, list: &mut [u64], address: u64, size: u64, last: bool) -> bool {
        // Only first and count carry over between the native caller's appends.
        *pages = Pages {
            valid: false,
            ..*pages
        }
        .append(address, size, last, |index, value| {
            list[index as usize] = value;
        });
        pages.valid
    }

    let mut list = [0; LIST_CAPACITY as usize];
    let base = 0x10_0000_0000;
    let page_size = u64::from(PAGE_SIZE);
    for offset in 0..page_size {
        let mut pages = EMPTY;
        assert!(append(
            &mut pages,
            &mut list,
            base + offset,
            page_size - offset,
            false
        ));
        assert_eq!(pages.first, base + offset);
        assert!(!uses_list(pages.count));
        assert_eq!(second(pages.count, 0x7000, || list[0]), 0);
        assert!(append(&mut pages, &mut list, 0x3000, page_size, false));
        assert!(!uses_list(pages.count));
        assert_eq!(second(pages.count, 0x7000, || list[0]), 0x3000);
        assert!(append(&mut pages, &mut list, 0x5000, 7, true));
        assert!(uses_list(pages.count));
        assert_eq!(second(pages.count, 0x7000, || list[0]), 0x7000);
        assert_eq!(&list[..2], &[0x3000, 0x5000]);
    }

    let mut invalid = EMPTY;
    assert!(!append(&mut invalid, &mut list, base, 0, true));
    assert!(!append(&mut invalid, &mut list, base, 3, false));
    assert!(append(&mut invalid, &mut list, base + 3, 4093, false));
    assert!(!append(&mut invalid, &mut list, 0x3001, 4095, true));
    let max_bytes = page_size * u64::from(LIST_CAPACITY);
    let mut full = EMPTY;
    assert!(append(&mut full, &mut list, base + 7, max_bytes, true));
    assert_eq!(full.count, 513);
    assert_eq!(list[511], base + max_bytes);
    let mut too_many = EMPTY;
    assert!(!append(
        &mut too_many,
        &mut list,
        base,
        max_bytes + 4097,
        true
    ));
}

// Existing run_io workload in tests/drivers/nvme_host_test.cpp.
#[test]
fn completion_policy() {
    use Outcome::*;
    let commands = [
        Command::transfer(false, 0, 1, 4096, 0),
        Command::transfer(true, 0, 1, 4096, 0),
        Command::deallocate(4096, 1),
        Command::flush(),
    ];
    let results = [Success, NoRetry, Timeout, OutOfSync, DeviceError];
    for (index, mut command) in commands.into_iter().enumerate() {
        let words = command.word;
        for first in results {
            for last in results {
                for flags in 0..4 {
                    let cfs = flags & 1 != 0;
                    let recovered = flags & 2 != 0;
                    let mut sent = 0;
                    let mut resets = 0;
                    let ok = io::run(&mut command, |cmd| {
                        assert_eq!(cmd.word, words);
                        assert!(sent < 2);
                        let outcome = if sent == 0 { first } else { last };
                        sent += 1;
                        if outcome != Success && (lost_queue(outcome) || cfs) {
                            resets += 1;
                            if !recovered {
                                return None;
                            }
                        }
                        Some(outcome)
                    });
                    let reset = |r| r != Success && (cfs || r == Timeout || r == OutOfSync);
                    let again = index == 0
                        && first != NoRetry
                        && first != Success
                        && (!reset(first) || recovered);
                    assert_eq!(sent, 1 + u32::from(again));
                    assert_eq!(
                        resets,
                        u32::from(reset(first)) + u32::from(again && reset(last))
                    );
                    assert_eq!(ok, first == Success || (again && last == Success));
                }
            }
        }
    }
}
