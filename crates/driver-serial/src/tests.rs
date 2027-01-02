//! PL011 activation and queue transfers from tests/drivers/header_test.cpp at 92d42049.

use crate::line::Line;
use crate::port::{Port, Status};
use crate::pump::Registers;
use crate::queue::{Cursor, Flow, Queue};
use core::cell::Cell;
use core::mem::{MaybeUninit, swap};

#[derive(Default)]
struct Uart {
    integer: Cell<u32>,
    fraction: Cell<u32>,
    format: Cell<u32>,
}

impl Registers for Uart {
    fn read(&self, _: u32) -> u32 {
        0x30 // RX empty, TX full.
    }

    fn write(&self, offset: u32, value: u32) {
        match offset {
            0x24 => self.integer.set(value),
            0x28 => self.fraction.set(value),
            0x2c => self.format.set(value),
            _ => {}
        }
    }
}

fn empty_queue() -> Queue {
    Queue {
        cursor: Cursor { first: 0, count: 0 },
        bytes: [0; 4096],
    }
}

#[test]
fn activate_and_resume_full_queue() {
    let wire = Line {
        rate: 230_400,
        bits: 16,
        parity: 1,
        stops: 2,
        send_break: false,
    };
    let alternate = Line {
        rate: 19_200,
        bits: 14,
        parity: 3,
        stops: 4,
        send_break: false,
    };
    assert!(wire.valid());
    assert_eq!(wire.divisor(), 1736);
    assert_eq!(wire.format(), 0x70);
    assert_eq!(alternate.format(), 0x5e);

    let uart = Uart::default();
    let mut line = wire;
    let mut port = Port {
        line: &mut line,
        tx: &mut empty_queue(),
        rx: &mut empty_queue(),
        flags: &mut 0,
        flow: &mut Flow::default(),
    };
    for (settings, format) in [(wire, 0x70), (alternate, 0x5e)] {
        port.acquire();
        *port.line = settings;
        assert!(matches!(port.execute(&uart, 5, 1), Status::Success));
        assert_eq!(uart.format.get(), format);
        if format == 0x70 {
            assert_eq!((uart.integer.get() << 6) | uart.fraction.get(), 1736);
        }
    }
    *port.line = wire;
    // IOSerialFamily data-rate and data-size events carry long values.
    for rate in [0, 94] {
        assert!(!Line { rate, ..wire }.valid());
        assert!(matches!(
            port.execute(&uart, (12 << 2) | 3, rate),
            Status::BadArgument
        ));
    }
    assert!(!Line { bits: 15, ..wire }.valid());
    assert!(matches!(
        port.execute(&uart, (14 << 2) | 3, 15),
        Status::BadArgument
    ));
    for (sample, event) in [(0x872, 26), (0x221, 24), (0x1ff, 23)] {
        port.tx.bytes[0] = sample;
        port.tx.cursor.count = 1;
        assert_eq!(port.tx.event(), event << 2);
    }
    port.tx.cursor.count = 0;

    // Turn the TX queue into RX for each dequeue, then resume at the first unaccepted byte.
    let stream: [u8; 4096 + 150] = core::array::from_fn(|i| i as u8);
    let mut sent = port.send(&uart, &stream).count as usize;
    assert_eq!(sent, 4096);
    assert_ne!(port.observe(&uart, 0, 0).flags & 0x0080_0000, 0);
    for i in 0..150 {
        swap(&mut port.tx, &mut port.rx);
        assert_eq!(port.dequeue(&uart, false).value, i);
        swap(&mut port.tx, &mut port.rx);
        sent += port.send(&uart, &stream[sent..]).count as usize;
    }
    swap(&mut port.tx, &mut port.rx);
    let mut received = [MaybeUninit::new(0); 4096];
    assert_eq!(port.read(&uart, &mut received, 4096).count, 4096);
    #[allow(unsafe_code, reason = "Read the initialized queue output")]
    // SAFETY: Each slot starts initialized and Port::read only writes bytes.
    let bytes = unsafe { received.assume_init_ref() };
    for (i, &byte) in bytes.iter().enumerate() {
        assert_eq!(byte, (i + 150) as u8);
    }
    swap(&mut port.tx, &mut port.rx);
    assert_ne!(port.observe(&uart, 0, 0).flags & 0x0400_0000, 0);
}
