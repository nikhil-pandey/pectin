//! PCIe selector and range cases from tests/drivers/rp1_test.cpp at 3eb82d8a.
use super::{Endpoint, Registers, discover};
use core::cell::Cell;

struct Bridge([Cell<u32>; 0x9004 / 4]);

impl Bridge {
    fn new() -> Self {
        let bridge = Self([const { Cell::new(0) }; 0x9004 / 4]);
        for (offset, value) in [
            (0x9000, 0xc0ffee),
            (0x4068, 0x30),
            (0x8000, 0x0001_1de4),
            (0x8004, 0x100006),
            (0x8008, 0x0200_0002),
            (0x8014, 0x8000_0000),
            (0x400c, 0x8000_0000),
            (0x4080, 0x1c),
            (0x4084, 0x1c),
            (0x4070, 0xf0_0000),
        ] {
            bridge.at(offset).set(value);
        }
        bridge
    }

    fn at(&self, offset: u32) -> &Cell<u32> {
        &self.0[offset as usize / 4]
    }

    fn inspect(&self) -> Endpoint {
        let buses = self.read(0x18);
        let index = self.read(0x9000);
        let endpoint = discover(self).unwrap_or_default();
        assert_eq!(self.read(0x18), buses);
        assert_eq!(self.read(0x9000), index);
        endpoint
    }
}

impl Registers for Bridge {
    fn read(&self, offset: u32) -> u32 {
        if (0x8000..0x9000).contains(&offset) {
            let bus = (self.at(0x18).get() >> 8) & 255;
            assert_eq!(self.at(0x9000).get(), bus << 20);
        }
        self.at(offset).get()
    }

    fn write(&self, offset: u32, value: u32) {
        assert!(matches!(offset, 0x18 | 0x9000));
        self.at(offset).set(value);
    }
}

#[test]
fn discovery_restores_bus_and_checks_entire_window() {
    let bridge = Bridge::new();
    let endpoint = bridge.inspect();
    assert_eq!(endpoint.base, 0x1c_0000_0000);
    assert_eq!(endpoint.class_revision, 0x0200_0002);

    // Firmware can set another bus, class and BAR offset. No Ethernet class is required.
    bridge.at(0x18).set(0x30300);
    bridge.at(0x8008).set(0x0880_0003);
    bridge.at(0x8014).set(0x8040_0000);
    let endpoint = bridge.inspect();
    assert_eq!(endpoint.base, 0x1c_0040_0000);
    assert_eq!(endpoint.class_revision, 0x0880_0003);
    for offset in [0x4068, 0x8000, 0x8004, 0x8014, 0x4070] {
        let missing = Bridge::new();
        missing.at(offset).set(0);
        assert_eq!(missing.inspect().base, 0);
    }
    bridge.at(0x8014).set(0x8100_0000);
    assert_eq!(bridge.inspect().base, 0);
}
