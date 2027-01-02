//! Queue and receive checks from tests/drivers/ethernet_host_test.cpp at 4aab686b.
#![forbid(unsafe_code)]

use super::queues::{Pages, Registers, allocate_pages, program};
use super::{Delivery, Receive, Receiver, drain};
use core::cell::{Cell, RefCell};
use std::vec;
use std::vec::Vec;

#[test]
fn rings() {
    for head in 0..512 {
        for tail in 0..512 {
            assert_eq!(
                super::available(head, tail, 511),
                511 - ((512 + head - tail) % 512)
            );
        }
    }
    let frame = super::received(0xc040, 0);
    assert!(frame.complete && frame.bytes == 64);
    assert!(!super::received(0x8040, 0).complete && !super::received(0x4040, 0).complete);
}

struct Sink {
    low: [Cell<u32>; 8],
    status: [Cell<u32>; 8],
    reads: Cell<u32>,
    delivered: Cell<u32>,
    dropped: Cell<u32>,
    errors: Cell<u32>,
}

impl Receiver for Sink {
    fn acquire(&self) {
        self.reads.set(self.reads.get() + 1);
    }

    fn low(&self, slot: u32) -> u32 {
        self.low[slot as usize].get()
    }

    fn status(&self, slot: u32) -> u32 {
        self.status[slot as usize].get()
    }

    fn replace(&self, slot: u32, frame: Delivery) -> u64 {
        assert!((14..=2046).contains(&frame.bytes));
        if slot == 2 {
            return 0;
        }
        assert!(matches!(slot, 6 | 1));
        assert_eq!(frame.checked.flags, if slot == 6 { 0x300 } else { 0xf00 });
        assert_eq!(frame.checked.sum, if slot == 6 { 0 } else { 0xffff });
        self.delivered.set(self.delivered.get() + 1);
        u64::from(slot + 1) * 2048
    }

    fn recycle(&self, slot: u32, complete: bool) -> u64 {
        let counter = if complete {
            &self.dropped
        } else {
            &self.errors
        };
        counter.set(counter.get() + 1);
        u64::from(slot + 1) * 2048
    }

    fn write(&self, slot: u32, words: Receive) {
        self.status[slot as usize].set(0);
        self.low[slot as usize].set(words.low);
    }

    fn append(&self) {}
}

#[test]
fn receive_packets() {
    let sink = Sink {
        low: [const { Cell::new(1) }; 8],
        status: [const { Cell::new(0xc000 | 64) }; 8],
        reads: Cell::new(0),
        delivered: Cell::new(0),
        dropped: Cell::new(0),
        errors: Cell::new(0),
    };
    sink.low[3].set(0);
    sink.status[5].set(0x4000 | 30);
    sink.status[6].set(0xc000 | 14 | (1 << 22));
    sink.status[7].set(0xc000 | 2047);
    sink.status[0].set(0xc000 | 13);
    sink.status[1].set(0xc000 | 2046 | (2 << 22));
    let mut cursor = 5;
    assert_eq!(drain(&sink, &mut cursor, 7, 2, 2046).taken, 2);
    assert_eq!(cursor, 7);
    assert_eq!(drain(&sink, &mut cursor, 7, 8, 2046).taken, 4);
    assert_eq!(cursor, 3);
    assert_eq!((sink.reads.get(), sink.delivered.get()), (8, 2));
    assert_eq!((sink.dropped.get(), sink.errors.get()), (3, 1));
    assert!(super::checksum(0).flags == 0 && super::checksum(3 << 22).sum == 65535);
}

#[derive(Default)]
struct Memory {
    fail: u32,
    requests: Cell<u32>,
    mappings: Cell<u32>,
    owners: [Cell<u32>; 4],
}

impl Pages for Memory {
    fn allocate(&self, index: u32, uncached: bool) -> bool {
        let id = self.requests.get() + 1;
        assert_eq!(uncached, id != 4);
        self.requests.set(id);
        if id == self.fail {
            return false;
        }
        self.owners[index as usize].set(id);
        true
    }

    fn prepare(&self, index: u32, uncached: bool) -> bool {
        let id = self.owners[index as usize].get();
        assert!((1..=4).contains(&id));
        assert_eq!(self.requests.get(), 4);
        assert_eq!(uncached, id != 4);
        self.mappings.set(self.mappings.get() + 1);
        self.mappings.get() + 4 != self.fail
    }
}

#[derive(Default)]
struct QueueRegisters(RefCell<Vec<(u32, u32)>>);

impl Registers for QueueRegisters {
    fn configure(&self, _: u32, _: u32) {} // Only queue bases and IRQ writes are recorded.

    fn write(&self, offset: u32, value: u32) {
        let mut records = self.0.borrow_mut();
        assert!(records.len() < 25);
        records.push((offset, value));
    }
}

#[test]
fn queues() {
    for fail in 0..=8 {
        let memory = Memory {
            fail,
            ..Memory::default()
        };
        assert_eq!(allocate_pages(&memory), fail == 0);
        assert_eq!(memory.requests.get(), 4);
        assert_eq!(
            memory.mappings.get(),
            if (1..=4).contains(&fail) { 0 } else { 4 }
        );
    }
    for flags in 0..256 {
        let registers = QueueRegisters::default();
        program(
            &registers,
            0x11_8001_0000,
            0x12_f004_0000,
            0x14_0006_0000,
            flags,
            2048,
        );
        let mut expected = vec![
            (0x18, 0x8001_0000),
            (0x4d4, 17),
            (0x1c, 0xf004_0000),
            (0x4c8, 18),
        ];
        for id in 1..=7 {
            if flags & (1 << id) != 0 {
                expected.push((0x47c + id * 4, 0x60000));
                expected.push((0x43c + id * 4, 0x60010));
                expected.push((0x61c + id * 4, u32::MAX));
            }
        }
        assert_eq!(registers.0.into_inner(), expected);
    }
}
