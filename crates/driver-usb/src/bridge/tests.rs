//! tests/drivers/usb_bridge_test.cpp with the configuration and write mask
//! from drivers/usb/apple_usb_bridge.hpp (Cam396/ProjectMalum, MIT, copyright (c) 2026 cam396).
use super::{AtomicU8, Bridge, CONFIG_SIZE, FUNCTIONS};

fn bridge() -> Bridge {
    let mut config = [0; CONFIG_SIZE];
    config[0..4].copy_from_slice(&[0xe4, 0x1d, 0x01, 0x00]);
    config[0x09..0x0c].copy_from_slice(&[0x30, 0x03, 0x0c]);
    config[0x2c..0x30].copy_from_slice(&[0xe4, 0x1d, 0x01, 0x00]);
    config[0x3d] = 1;
    config[0x60] = 0x30;
    config[0x61] = 0x20;
    Bridge {
        functions: [config; FUNCTIONS].map(|bytes| bytes.map(AtomicU8::new)),
    }
}

fn write_mask() -> [u8; CONFIG_SIZE] {
    let mut mask = [0; CONFIG_SIZE];
    mask[0x04] = 0x46;
    mask[0x05] = 0x05;
    mask[0x0c] = 0xff;
    mask[0x0d] = 0xff;
    mask[0x12] = 0xf0;
    mask[0x13] = 0xff;
    mask[0x3c] = 0xff;
    mask[0x61] = 0x3f;
    mask
}

#[test]
fn pci_configuration_and_bar_routing() {
    let bridge = bridge();
    let mask = write_mask();
    let second = 1 << 11;
    for space in [0, second] {
        assert_eq!(bridge.read(space, 0, 4), 0x0001_1de4);
        assert_eq!(bridge.read(space, 8, 4), 0x0c03_3000);
        assert_eq!(bridge.read(space, 0x3d, 1), 1);
        bridge.write(&mask, space, 0, 4, 0);
        assert_eq!(bridge.read(space, 0, 2), 0x1de4);
        bridge.write(&mask, space, 4, 2, 0xffff);
        assert_eq!(bridge.read(space, 4, 2), 0x0546);
        bridge.write(&mask, space, 0x10, 4, u32::MAX);
        assert_eq!(bridge.read(space, 0x10, 4), 0xfff0_0000);
    }
    assert_eq!(bridge.controller(0), -1);
    assert_eq!(bridge.controller(1), -1);
    bridge.write(&mask, 0, 0x10, 4, 0x4010_0000);
    bridge.write(&mask, second, 0x10, 4, 0x4000_0000);
    assert_eq!(bridge.controller(0), 1);
    assert_eq!(bridge.controller(1), 0);
    assert_eq!(bridge.controller(2), -1);
    assert_eq!(bridge.read(1 << 16, 0, 4), u32::MAX);
    assert_eq!(bridge.read(2 << 11, 0, 2), 0xffff);
    assert_eq!(bridge.read(1 << 8, 0, 1), 0xff);
    assert_eq!(bridge.read(1 << 24, 0, 4), 0);
}
