// SPDX-License-Identifier: MIT
//! Scripted register traffic from tests/drivers/monitor_controller_test.cpp at 064a5345.
use crate::ddc::{self, Reply};
use core::cell::{Cell, RefCell};
use core::mem::MaybeUninit;
use std::vec::Vec;

const CLOCK: u32 = 0x120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Read(u32, u32),
    Write(u32, u32),
}
use Access::*;

struct Bus<'a> {
    samples: &'a [u32],
    polls: Cell<usize>,
    trace: RefCell<Vec<Access>>,
    time: Cell<u64>,
    elapsed: u64,
}

impl<'a> Bus<'a> {
    fn new(samples: &'a [u32]) -> Self {
        Self {
            samples,
            polls: Cell::new(0),
            trace: RefCell::default(),
            time: Cell::new(0),
            elapsed: 20,
        }
    }
}

impl ddc::Bus for Bus<'_> {
    fn write(&self, offset: u32, value: u32) {
        self.trace.borrow_mut().push(Write(offset, value));
    }

    fn read(&self, offset: u32) -> u32 {
        let value = if offset == 0x2c {
            let polls = self.polls.get();
            assert!(!self.samples.is_empty() && polls < 4000);
            self.polls.set(polls + 1);
            self.samples[polls.min(self.samples.len() - 1)]
        } else {
            assert!((0x30..0x50).contains(&offset) && offset.is_multiple_of(4));
            0x8382_8180 + (offset - 0x30) * 0x0101_0101
        };
        self.trace.borrow_mut().push(Read(offset, value));
        value
    }

    fn now(&self) -> u64 {
        self.time.get()
    }

    fn delay(&self, us: u32) {
        assert_eq!(us, 20);
        self.time.set(self.time.get() + self.elapsed);
    }
}

// Surround the 32-byte reply with a byte on both sides, as in combined_read.
struct Buffer {
    bytes: [MaybeUninit<u8>; 34],
    last: MaybeUninit<u32>,
}

impl Buffer {
    fn new(last: u32) -> Self {
        Self {
            bytes: [MaybeUninit::new(0); 34],
            last: MaybeUninit::new(last),
        }
    }

    #[allow(unsafe_code, reason = "Inspect the initialized reply and guard bytes")]
    fn bytes(&self) -> [u8; 34] {
        // SAFETY: All bytes start initialized and probe only writes complete bytes.
        self.bytes.map(|byte| unsafe { byte.assume_init() })
    }

    #[allow(unsafe_code, reason = "Inspect the initialized status word")]
    fn status(&self) -> u32 {
        // SAFETY: The status starts initialized and probe only writes a complete u32.
        unsafe { self.last.assume_init() }
    }
}

fn read(bus: &Bus, offset: u32, out: &mut Buffer, clock: u32, save_status: bool) -> bool {
    let bytes = (&mut out.bytes[1..33]).try_into().unwrap();
    let last = save_status.then_some(&mut out.last);
    matches!(
        ddc::probe(bus, offset, Some(clock), Some(bytes), last),
        Reply::Edid | Reply::NotEdid
    )
}

#[test]
fn combined_read() {
    let bus = Bus::new(&[0x41, 0x43, 0x03]);
    let mut out = Buffer::new(0);
    assert!(read(&bus, 224, &mut out, CLOCK, true));
    assert_eq!(out.status(), 3);
    assert_eq!(bus.time.get(), 20);
    let bytes = out.bytes();
    assert_eq!((bytes[0], bytes[33]), (0, 0));
    for i in 0..32 {
        assert_eq!(bytes[i + 1], 0x80 + i as u8);
    }
    let mut expected = std::vec![
        Write(0x2c, 0),
        Write(0x50, 0x40),
        Write(0, 0xa0),
        Write(4, 224),
        Write(0x24, 1),
        Write(0x28, CLOCK),
        Write(0x2c, 0x41),
        Read(0x2c, 0x41),
        Read(0x2c, 0x43),
        Write(0x2c, 0x40),
        Write(0, 0xa1),
        Write(0x24, 32),
        Write(0x28, CLOCK | 1),
        Write(0x2c, 1),
        Read(0x2c, 3),
    ];
    for i in (0..32).step_by(4) {
        expected.push(Read(0x30 + i, 0x8382_8180 + i * 0x0101_0101));
    }
    expected.push(Write(0x2c, 0));
    assert_eq!(bus.trace.into_inner(), expected);
}

#[test]
fn segment_read() {
    let bus = Bus::new(&[0x43, 0x43, 0x03]);
    let mut out = Buffer::new(0);
    assert!(read(&bus, 256 + 96, &mut out, CLOCK, false));
    let expected = [
        Write(0x2c, 0),
        Write(0x50, 0x40),
        Write(0, 0x60),
        Write(4, 1),
        Write(0x24, 1),
        Write(0x28, CLOCK),
        Write(0x2c, 0x51),
        Read(0x2c, 0x43),
        Write(0x2c, 0x50),
        Write(0, 0xa0),
        Write(4, 96),
        Write(0x24, 1),
        Write(0x28, CLOCK),
        Write(0x2c, 0x51),
        Read(0x2c, 0x43),
        Write(0x2c, 0x50),
        Write(0, 0xa1),
        Write(0x24, 32),
        Write(0x28, CLOCK | 1),
        Write(0x2c, 1),
        Read(0x2c, 3),
    ];
    let trace = bus.trace.into_inner();
    assert_eq!(trace.len(), expected.len() + 9);
    assert!(trace.starts_with(&expected));

    // A display without segments refuses the first byte.
    let old = Bus::new(&[0x47]);
    assert!(!read(&old, 256, &mut out, CLOCK, true));
    assert_eq!(out.status(), 0x47);
    assert_eq!(old.polls.get(), 1);
    assert_eq!(old.trace.borrow().last(), Some(&Write(0x2c, 0)));
}

#[test]
fn boundaries() {
    let mut out = Buffer::new(123);
    for offset in [0, 1, 96, 128] {
        let bus = Bus::new(&[0x43, 3]);
        assert!(read(&bus, offset, &mut out, CLOCK, false));
    }
    let bus = Bus::new(&[]);
    for offset in [97, 127, 225, 255, 353, 512, u32::MAX] {
        assert!(!read(&bus, offset, &mut out, CLOCK, true));
    }
    assert!(matches!(
        ddc::probe(&bus, 0, Some(CLOCK), None, Some(&mut out.last)),
        Reply::Unavailable
    ));
    assert!(!read(&bus, 0, &mut out, CLOCK | 1, true));
    assert!(!ddc::write(&bus, 0x20, 3, Some(CLOCK | 1)));
    assert!(bus.trace.borrow().is_empty());
    assert_eq!(out.status(), 123);
    assert_eq!(bus.time.get(), 0);
}

#[test]
fn failures() {
    for second in [false, true] {
        for timeout in [false, true] {
            let status = (if second { 0 } else { 0x40 }) | if timeout { 5 } else { 7 };
            let samples = [0x41, 0x43, status];
            let bus = Bus::new(if second { &samples } else { &samples[2..] });
            let mut out = Buffer::new(0);
            assert!(!read(&bus, 0, &mut out, CLOCK, true));
            assert_eq!(out.status(), status);
            assert_eq!(
                bus.time.get(),
                u64::from(second) * 20 + u64::from(timeout) * 30_000
            );
            assert_eq!(
                bus.polls.get(),
                usize::from(second) * 2 + if timeout { 1500 } else { 1 }
            );
            assert_eq!(out.bytes(), [0; 34]);
            for &access in bus.trace.borrow().iter() {
                match access {
                    Read(offset, _) => assert_eq!(offset, 0x2c),
                    Write(0, value) if !second => assert_eq!(value, 0xa0),
                    _ => {}
                }
            }
            assert_eq!(bus.trace.borrow().last(), Some(&Write(0x2c, 0)));
        }
    }
}

#[test]
fn poll_limits() {
    for elapsed in [0, 30_000] {
        let bus = Bus {
            elapsed,
            ..Bus::new(&[1])
        };
        assert!(!ddc::write(&bus, 0x20, 3, Some(CLOCK)));
        assert_eq!(bus.polls.get(), if elapsed == 0 { 1500 } else { 1 });
        assert_eq!(bus.trace.borrow().last(), Some(&Write(0x2c, 0)));
    }
}

#[test]
fn recorded_statuses() {
    for terminal in [0x43, 3, 0x47] {
        let samples = [0x51, 1, 0x11, 0x21, 0, terminal];
        let bus = Bus::new(&samples);
        assert_eq!(ddc::write(&bus, 0x20, 3, Some(0x90)), terminal != 0x47);
        assert_eq!(bus.polls.get(), 6);
        assert_eq!(bus.trace.borrow().last(), Some(&Write(0x2c, 0)));
    }
}

#[test]
fn scdc_write() {
    for status in [3, 7] {
        let samples = [status];
        let bus = Bus::new(&samples);
        assert_eq!(ddc::write(&bus, 0x20, 3, Some(CLOCK)), status == 3);
        assert_eq!(
            bus.trace.into_inner(),
            [
                Write(0x2c, 0),
                Write(0x50, 0x40),
                Write(0, 0xa8),
                Write(4, 0x320),
                Write(0x24, 2),
                Write(0x28, CLOCK),
                Write(0x2c, 1),
                Read(0x2c, status),
                Write(0x2c, 0),
            ]
        );
    }
}
