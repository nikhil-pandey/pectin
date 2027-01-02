//! Skywalk packet cases from tests/wifi/test_wifi_native_skywalk.cpp at 67c66f0e.
//! transmit_order in tests.rs covers the corresponding category and ring cases.

use crate::skywalk_packet::{
    self as packet, Completion, FRAME_MAX, Fragment, Receive, Transmission, Transmit,
};
use core::mem::MaybeUninit;

struct Pool {
    segment: [u8; 2048],
    available: bool,
    capacity: u32,
    length: usize,
    offset: u16,
    allocated: usize,
    recycled: usize,
    received: Option<usize>,
    error: i32,
}

impl Receive for Pool {
    type Packet = usize;
    type Buffer = usize;

    fn allocate(&mut self, flags: u32) -> Option<usize> {
        assert_eq!(flags, 0);
        if !self.available {
            return None;
        }
        self.allocated += 1;
        Some(1)
    }

    fn prepare(&mut self, packet: usize) -> Option<usize> {
        assert_eq!(packet, 1);
        Some(32)
    }

    fn capacity(&self, _: usize) -> u32 {
        self.capacity
    }

    fn fill(&mut self, _: usize, buffer: usize, offset: u16, frame: &[u8]) -> bool {
        self.offset = offset;
        self.length = frame.len();
        self.segment[buffer..buffer + frame.len()].copy_from_slice(frame);
        true
    }

    fn enqueue(&mut self, packet: usize, flags: u32) -> bool {
        assert_eq!(flags, 0);
        if self.error != 0 {
            return false;
        }
        self.received = Some(packet);
        true
    }

    fn recycle(&mut self, packet: usize) {
        assert_eq!(packet, 1);
        self.recycled += 1;
    }
}

#[test]
fn receive() {
    let mut pool = Pool {
        segment: [0; 2048],
        available: true,
        capacity: 1600,
        length: 0,
        offset: 1,
        allocated: 0,
        recycled: 0,
        received: None,
        error: 0,
    };
    let mut frame = [0; 1514];
    frame[0] = 2;
    frame[1513] = 0xff;
    assert!(packet::receive(&mut pool, &frame));
    assert_eq!(
        (pool.received, pool.allocated, pool.recycled),
        (Some(1), 1, 0)
    );
    assert_eq!((pool.length, pool.offset), (frame.len(), 0));
    assert_eq!((pool.segment[32], pool.segment[32 + 1513]), (2, 0xff));
    pool.received = None;
    pool.error = 5;
    assert!(!packet::receive(&mut pool, &frame));
    assert_eq!((pool.received, pool.allocated, pool.recycled), (None, 2, 1));
    pool.capacity = 20;
    assert!(!packet::receive(&mut pool, &frame));
    assert_eq!((pool.allocated, pool.recycled), (3, 2));
    assert!(!packet::receive(&mut pool, &frame[..13]));
    assert_eq!(pool.allocated, 3);
    pool.available = false;
    assert!(!packet::receive(&mut pool, &frame));
    assert_eq!(pool.recycled, 2);
}

struct Packet {
    segment: [u8; 2048],
    payload_offset: u16,
    sent: usize,
    completed: usize,
}

impl Transmit for Packet {
    type Buffer = usize;

    fn count(&self) -> u32 {
        2
    }

    fn buffers(&self, out: &mut [Option<usize>]) -> bool {
        out.copy_from_slice(&[Some(16), Some(512)]);
        true
    }

    fn fragment(&self, start: usize) -> Fragment {
        if start == 16 {
            Fragment {
                length: 10,
                offset: 4,
                capacity: 64,
            }
        } else {
            Fragment {
                length: 8,
                offset: self.payload_offset,
                capacity: 64,
            }
        }
    }

    fn read(&self, buffer: usize, offset: u16, bytes: &mut [MaybeUninit<u8>]) -> bool {
        let start = buffer + offset as usize;
        for (byte, &value) in bytes.iter_mut().zip(&self.segment[start..]) {
            byte.write(value);
        }
        true
    }
}

impl Completion for Packet {
    fn enqueue(&mut self, flags: u32) -> bool {
        assert_eq!(flags, 0);
        self.completed += 1;
        true
    }

    fn complete(&mut self) {
        self.completed += 1;
    }
}

impl Packet {
    fn send(&mut self, radio: Transmission) -> Transmission {
        let mut frame = [MaybeUninit::new(0xff); FRAME_MAX];
        let result = if let Some(size) = packet::assemble(self, &mut frame) {
            assert_eq!(size, 18);
            // SAFETY: Every scratch byte starts initialized, and the
            // model only writes initialized segment bytes into it.
            #[allow(unsafe_code)]
            let data = unsafe { frame[..size].assume_init_ref() };
            for (index, &byte) in data.iter().enumerate() {
                assert_eq!(byte, index as u8);
            }
            self.sent += 1;
            radio
        } else {
            Transmission::Dropped
        };
        packet::finish(self, result);
        result
    }
}

#[test]
fn transmit() {
    let mut packet = Packet {
        segment: [0; 2048],
        payload_offset: 6,
        sent: 0,
        completed: 0,
    };
    for byte in 0..10 {
        packet.segment[20 + byte] = byte as u8;
    }
    for byte in 0..8 {
        packet.segment[518 + byte] = 10 + byte as u8;
    }
    assert_eq!(packet.send(Transmission::Retry), Transmission::Retry);
    assert_eq!((packet.completed, packet.sent), (0, 1));
    assert_eq!(packet.send(Transmission::Sent), Transmission::Sent);
    assert_eq!((packet.completed, packet.sent), (1, 2));
    packet.payload_offset = 60;
    assert_eq!(packet.send(Transmission::Sent), Transmission::Dropped);
    assert_eq!((packet.completed, packet.sent), (2, 2));
}
