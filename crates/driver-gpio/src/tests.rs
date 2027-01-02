//! RP1 request and controller isolation cases from header_test.cpp and rp1_test.cpp at 92d42049.
//! Pin ownership and register model from tests/drivers/header_pins.cpp at 8e46d352.
#![forbid(unsafe_code)]

use crate::pins::{Claims, Pin, Region, Register, Registers};
use crate::requests::{RequestHeader, accepts, permits, valid};

// Use the public RP1IO.h operation and controller numbers independently of requests.rs.
#[test]
fn controller_access() {
    for op in 0..=9 {
        assert_eq!(accepts(1, op), matches!(op, 0 | 6));
        assert_eq!(accepts(2, op), matches!(op, 0 | 7));
        assert_eq!(accepts(0, op), op <= 5 || op == 8);
        assert!(permits(op, true, 501) && permits(op, false, 0));
        assert_eq!(permits(op, false, 501), op == 0);
    }
}

#[test]
fn request_fields() {
    let mut request = RequestHeader::default();
    assert!(!valid(0, &request));
    request.version = 1;
    assert!(valid(0, &request) && !valid(99, &request));

    request.timeout_ms = 1;
    assert!(valid(5, &request) && !valid(2, &request));
    request.timeout_ms = 1001;
    assert!(!valid(5, &request));
    request.timeout_ms = 0;

    request.target = 0x44;
    request.write_count = 1;
    request.read_count = 4;
    assert!(valid(6, &request));
    request.read_count = 257;
    assert!(!valid(6, &request));
    request.target = 0x78;
    request.read_count = 1;
    assert!(!valid(6, &request));

    request.target = 1;
    request.hz = 1_000_000;
    assert!(valid(7, &request));
    request.mode = 4;
    assert!(!valid(7, &request));
}

struct Words([u32; 128]);

impl Words {
    fn read(&self, offset: u32) -> u32 {
        self.0[(offset / 4) as usize]
    }

    fn write(&mut self, offset: u32, value: u32) {
        if offset >= 0x3000 {
            self.0[((offset - 0x3000) / 4) as usize] &= !value;
        } else if offset >= 0x2000 {
            self.0[((offset - 0x2000) / 4) as usize] |= value;
        } else {
            self.0[(offset / 4) as usize] = value & !(1 << 28);
        }
    }
}

struct Bank {
    control: Words,
    pads: Words,
    rio: Words,
}

impl Registers for Bank {
    fn read(&self, register: Register) -> u32 {
        let (region, offset) = register.address();
        match region {
            Region::Control => self.control.read(offset),
            Region::Pads => self.pads.read(offset),
            Region::Rio => self.rio.read(offset),
        }
    }

    fn write(&mut self, register: Register, value: u32) {
        let (region, offset) = register.address();
        match region {
            Region::Control => self.control.write(offset, value),
            Region::Pads => self.pads.write(offset, value),
            Region::Rio => self.rio.write(offset, value),
        }
    }
}

#[test]
fn pin_ownership_restoration_and_edges() {
    let mut pins = Bank {
        control: Words([0; 128]),
        pads: Words([0; 128]),
        rio: Words([0; 128]),
    };
    let mut claims = Claims::default();
    let (mut first, mut second) = (0, 0);
    let owner = core::ptr::from_mut(&mut first).cast();
    let other = core::ptr::from_mut(&mut second).cast();
    pins.control.write(17 * 8 + 4, 31);
    pins.pads.write(72, 0x56);
    pins.rio.write(0, 1 << 10);
    claims.reserved = 1 << 14;
    assert!(!claims.claim(&mut pins, 14, owner, 0, Some(true)));
    assert!(!claims.claim(&mut pins, 28, owner, 0, Some(true)));
    assert!(!claims.claim(&mut pins, 4, owner, 0, Some(true))); // alternate function
    assert!(claims.claim(&mut pins, 17, owner, 0, Some(true)));
    assert_eq!(pins.rio.read(0), (1 << 17) | (1 << 10));
    assert_eq!(pins.rio.read(4), 1 << 17);
    assert!(!claims.claim(&mut pins, 17, other, 0, None));
    claims.release(&mut pins, 17, other);
    assert_eq!(claims.used, 1 << 17);
    claims.release(&mut pins, 17, owner);
    assert_eq!(claims.used, 0);
    assert_eq!(pins.rio.read(0), 1 << 10);
    assert_eq!(pins.rio.read(4), 0);
    assert_eq!(pins.pads.read(72), 0x56);
    assert_eq!(pins.control.read(17 * 8 + 4), 31);
    assert!(claims.claim(&mut pins, 17, owner, 1, None));
    pins.control.write(17 * 8, 3 << 20);
    assert_eq!(Pin::new(17).unwrap().edges(&pins), 3);
    assert_eq!(pins.pads.read(72) & 12, 8);
}
