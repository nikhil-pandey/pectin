//! BridgeTests from tests/test_apple_usb.py.

use super::add_usb_bridge;
use crate::tree::DeviceTree;

const GIC: &str = "/device-tree/arm-io/gic";
const PCI: &str = "/device-tree/arm-io/pcie";

fn fixture() -> Result<DeviceTree, String> {
    let mut root = [0; 56];
    root[..4].copy_from_slice(&1u32.to_le_bytes());
    root[8..12].copy_from_slice(b"name");
    root[40..44].copy_from_slice(&12u32.to_le_bytes());
    root[44..].copy_from_slice(b"device-tree\0");
    let mut tree = DeviceTree::parse(&root)?;
    let ranges = [0, 1 << 36, 1 << 36].map(u64::to_le_bytes);
    tree.put("/device-tree/arm-io", "ranges", ranges.as_flattened())?;
    tree.put(GIC, "reg", [0; 32])?;
    tree.put_u32(GIC, "AAPL,phandle", 17)?;
    Ok(tree)
}

#[test]
fn bridge() -> Result<(), String> {
    let mut tree = fixture()?;
    add_usb_bridge(&mut tree, 0x200000)?;
    let (data, _) = tree.serialize_indexed()?;
    let again = DeviceTree::parse(&data)?;
    assert_eq!(
        again.get(PCI, "reg"),
        Some(&again.get(GIC, "reg").unwrap()[32..])
    );
    assert_eq!(
        again.get(PCI, "device-interrupt-parent"),
        again.get(GIC, "AAPL,phandle")
    );
    let ranges = again.get(PCI, "ranges").unwrap();
    assert_eq!(&ranges[..4], &0x0200_0000u32.to_le_bytes());
    assert_eq!(
        &ranges[4..],
        [0x4000_0000, 0, 0].map(u64::to_le_bytes).as_flattened()
    );
    assert!(add_usb_bridge(&mut tree, 0x200000).is_err());
    Ok(())
}

#[test]
fn invalid_frame_and_mapping() -> Result<(), String> {
    let mut tree = fixture()?;
    for address in [0, 1, 1 << 36] {
        assert!(add_usb_bridge(&mut tree, address).is_err());
    }
    tree.put(GIC, "reg", [0; 48])?;
    assert!(add_usb_bridge(&mut tree, 0x200000).is_err());
    assert!(!tree.contains(PCI));
    Ok(())
}
