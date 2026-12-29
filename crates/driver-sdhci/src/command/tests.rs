//! Direct port of CardProtocol and card_commands in tests/drivers/sdhci_host_test.cpp.
use super::{Host, Register, Request};
use core::cell::RefCell;

#[derive(Default)]
struct Trace {
    polls: u32,
    writes: u32,
    resets: u32,
    inhibits: u32,
    reads: u32,
    received: usize,
    expired: u32,
    mask: u32,
    last: u32,
    request: u32,
}

struct Protocol {
    stop: u32,
    result: u32,
    trace: RefCell<Trace>,
}

impl Host for Protocol {
    fn write(&self, offset: Register, value: u32) {
        let mut trace = self.trace.borrow_mut();
        trace.writes += 1;
        match offset as u32 {
            4 => assert!(value == 0x17040 || value == 0x17008),
            8 => assert_eq!(value, 0x1234),
            12 => trace.request = value,
            0x30 => trace.last = value,
            _ => panic!("unexpected command register"),
        }
    }

    fn available(&self, flags: u32) -> bool {
        let mut trace = self.trace.borrow_mut();
        if trace.inhibits != 0 {
            assert_eq!(flags, 2);
        } else {
            trace.mask = flags;
        }
        trace.inhibits += 1;
        self.stop != 0
    }

    fn recover(&self) {
        self.trace.borrow_mut().resets += 1;
    }

    fn inhibited(&self, _: u32) {
        assert_eq!(self.stop, 0);
    }

    fn busy_expired(&self, _: u32) {
        self.trace.borrow_mut().expired += 1;
    }

    fn poll(&self, event: u32, us: u64, spins: u32) -> u32 {
        let mut trace = self.trace.borrow_mut();
        trace.polls += 1;
        let data = trace.request & 16 != 0;
        if event == 1 {
            assert_eq!(spins, if data { 0 } else { 256 });
            assert_eq!(
                us,
                if trace.request >> 24 != 0 {
                    100000
                } else {
                    10000
                }
            );
        } else {
            assert_eq!(spins, 0);
            let time = if event == 32 {
                1000000
            } else if data {
                100000
            } else {
                500000
            };
            assert_eq!(us, time);
        }
        if trace.polls == self.stop {
            self.result
        } else {
            event | 0x40
        }
    }

    fn receive(&self, bytes: &mut [u8]) {
        assert!(matches!(bytes.len(), 8 | 64));
        self.trace.borrow_mut().received += bytes.len();
    }

    fn read(&self, offset: Register) -> u32 {
        let mut trace = self.trace.borrow_mut();
        assert_eq!(offset as u32, 0x10 + trace.reads * 4);
        trace.reads += 1;
        trace.reads
    }
}

#[test]
fn card_commands() {
    for index in 0..64 {
        for flags in 0..32 {
            for i in 0..8 {
                let stop = i / 2;
                let result = if i & 1 != 0 { 0x8003 } else { 0 };
                let card = Protocol {
                    stop,
                    result,
                    trace: RefCell::default(),
                };
                let mut reply = [0; 4];
                let busy = flags & 3 == 3;
                let request = Request {
                    index,
                    parameter: 0x1234,
                    flags,
                };
                let success = request.execute(&card, Some(&mut reply), &mut []);
                let trace = card.trace.into_inner();
                assert_eq!(trace.mask, if busy && index != 12 { 3 } else { 1 });
                assert_eq!(success, stop > if busy { 2 } else { 1 });
                if stop != 0 {
                    assert_eq!(trace.request, (index << 24) | (flags << 16));
                } else {
                    assert_eq!(trace.writes, 0);
                }
                assert_eq!(trace.resets, u32::from(stop != 0 && !success));
                assert_eq!(trace.expired, u32::from(busy && i == 4));
                assert_eq!(trace.reads, if success { 4 } else { 0 });
                assert_eq!(reply[3], trace.reads);
                if trace.resets != 0 && result != 0 {
                    assert_eq!(trace.last, result);
                }
            }
        }
    }
    for bytes in [8, 64] {
        for i in 0..10 {
            let stop = i / 2;
            let result = if i & 1 != 0 { 0x8023 } else { 0 };
            let card = Protocol {
                stop,
                result,
                trace: RefCell::default(),
            };
            let request = Request {
                index: 6,
                parameter: 0x1234,
                flags: 0x3a,
            };
            assert_eq!(
                request.execute(&card, None, &mut [0; 64][..bytes]),
                stop > 3
            );
            let trace = card.trace.into_inner();
            assert_eq!(trace.mask, 3);
            assert_eq!(trace.received, if stop > 2 { bytes } else { 0 });
            assert_eq!(trace.resets, u32::from(stop > 0 && stop <= 3));
            if stop != 0 {
                assert_eq!(trace.request, 0x063a0010);
            }
        }
    }
}
