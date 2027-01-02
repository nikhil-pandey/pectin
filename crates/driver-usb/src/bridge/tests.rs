//! tests/drivers/usb_bridge_test.cpp at d70ea55f. The production bridge owns the
//! configuration and mask adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
use super::Bridge;

#[test]
fn pci_configuration_and_bar_routing() {
    let bridge = Bridge::new();
    let second = 1 << 11;
    for space in [0, second] {
        assert_eq!(bridge.read(space, 0, 4), 0x0001_1de4);
        assert_eq!(bridge.read(space, 8, 4), 0x0c03_3000);
        assert_eq!(bridge.read(space, 0x3d, 1), 1);
        bridge.write(space, 0, 4, 0);
        assert_eq!(bridge.read(space, 0, 2), 0x1de4);
        bridge.write(space, 4, 2, 0xffff);
        assert_eq!(bridge.read(space, 4, 2), 0x0546);
        bridge.write(space, 0x10, 4, u32::MAX);
        assert_eq!(bridge.read(space, 0x10, 4), 0xfff0_0000);
    }
    assert_eq!(bridge.controller(0), -1);
    assert_eq!(bridge.controller(1), -1);
    bridge.write(0, 0x10, 4, 0x4010_0000);
    bridge.write(second, 0x10, 4, 0x4000_0000);
    assert_eq!(bridge.controller(0), 1);
    assert_eq!(bridge.controller(1), 0);
    assert_eq!(bridge.controller(2), -1);
    assert_eq!(bridge.read(1 << 16, 0, 4), u32::MAX);
    assert_eq!(bridge.read(2 << 11, 0, 2), 0xffff);
    assert_eq!(bridge.read(1 << 8, 0, 1), 0xff);
    assert_eq!(bridge.read(1 << 24, 0, 4), 0);
}
