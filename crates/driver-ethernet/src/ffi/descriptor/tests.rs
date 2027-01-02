//! GEM descriptor fixture from tests/drivers/ethernet_descriptors_test.cpp at 181c0545.
#![forbid(unsafe_code)]

use super::{Descriptor, Slot, TxMeta};
use crate::ffi::transmit::{Queue, submit};
use crate::ring::{self, Fragment, Receive, queues};
use core::cell::{Cell, RefCell};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

// A single CPU owns this initialized slot. Cell lets the fence callbacks
// inspect the same words that the driver writes with volatile stores.
fn entry(slot: &Cell<Descriptor>) -> Slot<'_> {
    Slot::from_cell(slot)
}

struct Startup {
    received: [Cell<Receive>; 512],
    status: [Cell<u32>; 512],
}

impl queues::Rings for Startup {
    fn park(&self, _: u32, _: u32) {}
    fn reset_tx(&self, slot: u32, idle: u32) {
        self.status[slot as usize].set(idle);
    }
    fn finish_tx(&self) {}
    fn allocate_rx(&self, _: u32) -> u64 {
        0x1033221100
    }
    fn arm_rx(&self, slot: u32, words: Receive) {
        self.received[slot as usize].set(words);
    }
}

struct Chain<'a>(&'a [Fragment]);

impl ring::Mapping for Chain<'_> {
    type Part = usize;
    fn next(&self, part: usize) -> Option<usize> {
        (part + 1 < self.0.len()).then_some(part + 1)
    }
    fn length(&self, part: usize) -> usize {
        self.0[part].bytes as usize
    }
    fn address(&self, part: usize, _: usize) -> u64 {
        self.0[part].address
    }
}

struct FixtureTx<F>(F);

impl<F> ring::Control for FixtureTx<F> {
    fn read(&self, _: u32) -> u32 {
        0
    }
    fn write(&self, _: u32, _: u32) {}
}

impl<F: Fn()> ring::Producer for FixtureTx<F> {
    fn stall(&self) {}
    fn commit(&self, _: u32, _: bool, _: u32) {
        (self.0)();
    }
    fn mark_pending(&self) {}
    fn sent(&self) {}
}

fn transmit(
    ring: &[Cell<Descriptor>; 512],
    head: u32,
    parts: &[Fragment; 3],
    count: usize,
    store: impl Fn(),
) -> u32 {
    let port = FixtureTx(store);
    let chain = Chain(&parts[..count]);
    let length = chain.0.iter().map(|part| part.bytes).sum();
    let mut mapped = [const { MaybeUninit::uninit() }; 3];
    let frame = submit(
        &chain,
        Some(0),
        &mut mapped,
        Queue {
            head,
            tail: head,
            mask: 511,
            busy: true,
        },
        |_| Fragment {
            address: 0,
            bytes: length,
        },
        |words, first| entry(&ring[words.slot as usize]).transmit(words, first, &port.0),
    );
    ring::finish(&port, &port, frame).next
}

#[test]
fn rings() {
    let startup = Startup {
        received: core::array::from_fn(|_| Cell::default()),
        status: core::array::from_fn(|_| Cell::default()),
    };
    queues::initialize(&startup, 511, 511);
    let ring = core::array::from_fn(|_| Cell::<Descriptor>::default());
    for (head, slot) in ring.iter().enumerate() {
        slot.set(Descriptor {
            low: 1,
            status: 123,
            ..Descriptor::default()
        });
        let mut fences = 0;
        entry(slot).receive(startup.received[head].get(), || {
            let words = slot.get();
            assert_eq!(words.high, 0x10);
            assert_eq!(words.status, 0);
            let low = if head == 511 { 0x33221102 } else { 0x33221100 };
            assert_eq!(words.low, if fences == 0 { 1 } else { low });
            fences += 1;
        });
        assert_eq!(fences, 2);
    }
    let parts = [
        Fragment {
            address: 0x1033221100,
            bytes: 100,
        },
        Fragment {
            address: 0x1122334400,
            bytes: 200,
        },
        Fragment {
            address: 0x1200000000,
            bytes: 300,
        },
    ];
    entry(&ring[510]).reset(startup.status[510].get());
    let fences = Cell::new(0);
    let next = transmit(&ring, 510, &parts, 3, || {
        let head = ring[510].get();
        assert_eq!(head.high, 0x10);
        assert_eq!(head.low, 0x33221100);
        assert_eq!(
            head.status,
            if fences.get() == 0 { 0x80000000 } else { 100 }
        );
        assert_eq!(ring[511].get().status, 0x40000000 | 200);
        assert_eq!(ring[0].get().status, 0x8000 | 300);
        fences.set(fences.get() + 1);
    });
    assert_eq!(fences.get(), 2);
    assert_eq!(next, 1);
    assert_eq!(transmit(&ring, 511, &parts, 1, || {}), 0);
    assert_eq!(ring[511].get().status, 0x40008064);
}

struct Completion {
    records: RefCell<[TxMeta; 8]>,
    ring: [Cell<Descriptor>; 8],
    packets: [NonNull<c_void>; 2],
    freed: Cell<usize>,
}

impl ring::Reclaimer for Completion {
    type Packet = NonNull<c_void>;

    fn acquire(&self) {}
    fn status(&self, slot: u32) -> u32 {
        entry(&self.ring[slot as usize]).status()
    }
    fn take(&self, slot: u32) -> (Option<Self::Packet>, u32, bool) {
        self.records.borrow_mut()[slot as usize].detach()
    }
    fn reset(&self, slot: u32, status: u32) {
        entry(&self.ring[slot as usize]).reset(status);
    }
    fn release(&self, packet: Self::Packet) {
        assert_eq!(packet, self.packets[self.freed.get()]);
        self.freed.set(self.freed.get() + 1);
    }
    fn publish(&self) {}
}

#[test]
fn release_packets() {
    let (mut head, mut tail) = (0u8, 0u8);
    let packets = [
        NonNull::from(&mut head).cast(),
        NonNull::from(&mut tail).cast(),
    ];
    let mut records = core::array::from_fn(|_| TxMeta::default());
    records[7] = TxMeta {
        packet: Some(packets[0]),
        descriptors: 3,
        bytes: 0,
        linear: false,
    };
    records[2] = TxMeta {
        packet: Some(packets[1]),
        descriptors: 1,
        bytes: 0,
        linear: true,
    };
    let queue = Completion {
        records: RefCell::new(records),
        ring: core::array::from_fn(|_| Cell::default()),
        packets,
        freed: Cell::new(0),
    };
    let mut cursor = 7;
    let mut busy = true;
    assert_eq!(ring::reclaim(&queue, &mut cursor, 3, 7, &mut busy), 0);
    entry(&queue.ring[7]).reset(1 << 31);
    assert_eq!(ring::reclaim(&queue, &mut cursor, 3, 7, &mut busy), 1);
    assert_eq!(queue.freed.get(), 1);
    assert_eq!(cursor, 2);
    assert!(busy && queue.records.borrow()[7].packet.is_none());
    assert_eq!(queue.ring[7].get().status, 0xc0000000);
    assert_eq!(queue.ring[0].get().status, 0x80000000);
    entry(&queue.ring[2]).reset(1 << 31);
    assert_eq!(ring::reclaim(&queue, &mut cursor, 3, 7, &mut busy), 1);
    assert_eq!(queue.freed.get(), 2);
    assert_eq!(cursor, 3);
    assert!(!busy);
}
