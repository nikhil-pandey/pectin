//! MDIO and negotiated link checks from tests/drivers/ethernet_host_test.cpp at 4aab686b.
#![forbid(unsafe_code)]

use super::{Mdio, Mode, access, configuration, negotiated};
use core::cell::Cell;

#[derive(Default)]
struct Phy {
    reads: Cell<u32>,
    writes: Cell<u32>,
    delays: Cell<u32>,
    last: Cell<u32>,
    stuck: Option<u32>,
}

impl Mdio for Phy {
    fn lock(&self) {}
    fn unlock(&self) {}

    fn read(&self, offset: u32) -> u32 {
        if offset == 0x34 {
            return 0xabcd_1234;
        }
        assert_eq!(offset, 8);
        self.reads.set(self.reads.get() + 1);
        if self.stuck == Some(self.writes.get()) || self.reads.get() & 1 != 0 {
            0
        } else {
            4
        }
    }

    fn write(&self, offset: u32, value: u32) {
        assert_eq!(offset, 0x34);
        self.writes.set(self.writes.get() + 1);
        self.last.set(value);
    }

    fn delay(&self, us: u32) {
        assert_eq!(us, 2);
        self.delays.set(self.delays.get() + 1);
    }
}

#[test]
fn link() {
    let phy = Phy::default();
    assert_eq!(access(&phy, 2, 1, 25, 0), 0x1234);
    assert_eq!((phy.last.get(), phy.delays.get()), (0x60e6_0000, 2));
    assert_eq!(access(&phy, 1, 0, 1, 0x4321), 0);
    assert_eq!(phy.last.get(), 0x5006_4321);

    let before = Phy {
        stuck: Some(0),
        ..Phy::default()
    };
    assert!(access(&before, 2, 1, 1, 0) < 0);
    assert_eq!((before.writes.get(), before.delays.get()), (0, 10_000));
    let after = Phy {
        stuck: Some(1),
        ..Phy::default()
    };
    assert!(access(&after, 1, 1, 1, 0) < 0);
    assert_eq!((after.writes.get(), after.delays.get()), (1, 10_001));

    let previous = Mode {
        mbps: 100,
        full: false,
    };
    assert!(negotiated(-1, previous).mbps == 100 && !negotiated(0xffff, previous).full);
    assert!(negotiated(2 << 8, previous).mbps == 10 && negotiated(2 << 8, previous).full);
    assert!(negotiated(3 << 8, previous).mbps == 100 && !negotiated(3 << 8, previous).full);
    assert!(negotiated(7 << 8, previous).mbps == 1000 && negotiated(7 << 8, previous).full);
    assert_eq!(
        configuration(
            Mode {
                mbps: 1000,
                full: true
            },
            false
        ),
        0x01d6_a542
    );
    assert_eq!(configuration(previous, true), 0x01d6_a151);
}
