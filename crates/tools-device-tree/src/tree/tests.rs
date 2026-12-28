//! TreeLocationTests from tests/test_tree.py.

use super::{DeviceTree, serial_device_offset};

fn node(name: &[u8], children: u32) -> [u8; 48] {
    let mut record = [0; 48];
    record[..4].copy_from_slice(&1u32.to_le_bytes());
    record[4..8].copy_from_slice(&children.to_le_bytes());
    record[8..12].copy_from_slice(b"name");
    record[40..44].copy_from_slice(&4u32.to_le_bytes());
    record[44..44 + name.len()].copy_from_slice(name);
    record
}

#[test]
fn silent_uart_renames_only_the_serial_property() -> Result<(), String> {
    let mut tree = DeviceTree::parse(&node(b"top", 0))?;
    tree.put("/top", "before", b"abc")?;
    tree.put_u32("/top", "serial-device", 42)?;
    tree.put("/top", "after", b"next")?;
    let (mut data, locations) = tree.serialize_indexed()?;
    let start = serial_device_offset(&data, locations["/top/serial-device"])?;
    // Stage 1 stores a single aligned word at offset four in the name.
    data[start + 4..start + 8].copy_from_slice(b"al\0\0");
    let again = DeviceTree::parse(&data)?;
    assert_eq!(again.get("/top", "serial-device"), None);
    assert_eq!(
        again.get("/top", "serial"),
        Some(42u32.to_le_bytes().as_slice())
    );
    assert_eq!(again.get("/top", "before"), Some(b"abc".as_slice()));
    assert_eq!(again.get("/top", "after"), Some(b"next".as_slice()));
    Ok(())
}

#[test]
fn invalid_serial_device_layout() -> Result<(), String> {
    let mut tree = DeviceTree::parse(&node(b"top", 0))?;
    tree.put_u32("/top", "serial-device", 42)?;
    tree.put_u32("/top", "serial-device-extra", 43)?;
    let (data, locations) = tree.serialize_indexed()?;
    let (value, size) = locations["/top/serial-device"];
    let unaligned = [b"\0".as_slice(), &data].concat();
    for (reason, blob, location) in [
        ("before tree", &data, (0, size)),
        ("unaligned", &unaligned, (value + 1, size)),
        ("wrong size", &data, (value, 8)),
        ("longer name", &data, locations["/top/serial-device-extra"]),
    ] {
        let error = serial_device_offset(blob, location).unwrap_err();
        assert!(error.contains("serial-device"), "{reason}");
    }
    Ok(())
}

#[test]
fn detach_keeps_duplicate_sibling_and_removes_descendants() -> Result<(), String> {
    let data = [
        node(b"top", 2),
        node(b"sub", 1),
        node(b"leaf", 0),
        node(b"sub", 0),
    ];
    let mut tree = DeviceTree::parse(data.as_flattened())?;
    assert!(tree.detach("/top/sub")?);
    assert!(!tree.detach("/top/sub")?);
    assert!(!tree.contains("/top/sub/leaf"));
    assert_eq!(tree.children("/top/sub/leaf"), None);
    assert_eq!(tree.children("/top").unwrap(), ["/top/sub#2"]);
    assert_eq!(
        tree.serialize()?,
        [node(b"top", 1), node(b"sub", 0)].as_flattened()
    );
    assert!(tree.detach("/top").is_err());
    Ok(())
}

#[test]
fn padding_and_duplicate_children() -> Result<(), String> {
    let data = [node(b"top", 2), node(b"sub", 0), node(b"sub", 0)];
    let mut tree = DeviceTree::parse(data.as_flattened())?;
    tree.put("/top/sub", "data", b"first")?;
    tree.put("/top/sub#2", "data", b"two")?;
    let (mut data, locations) = tree.serialize_indexed()?;
    let (start, size) = locations["/top/sub#2/data"];
    let extent = start..start + size;
    assert_eq!(data, tree.serialize()?);
    assert_eq!(&data[extent.clone()], b"two");
    assert_eq!(start % 4, 0);
    data[extent].copy_from_slice(b"new");
    let again = DeviceTree::parse(&data)?;
    assert_eq!(again.get("/top/sub", "data"), Some(b"first".as_slice()));
    assert_eq!(again.get("/top/sub#2", "data"), Some(b"new".as_slice()));
    Ok(())
}

#[test]
fn unreachable_property() -> Result<(), String> {
    let data = [node(b"top", 1), node(b"sub", 0)];
    let mut tree = DeviceTree::parse(data.as_flattened())?;
    tree.nodes.get_mut(&tree.root).unwrap().children.clear();
    let (_, locations) = tree.serialize_indexed()?;
    assert!(!locations.contains_key("/top/sub/name"));
    Ok(())
}
