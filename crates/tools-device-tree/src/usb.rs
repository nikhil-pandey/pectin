//! USB bridge for 26B131 from platform/device-tree/usb_bridge.py at 78de17a.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.

use crate::tree::DeviceTree;

#[cfg(test)]
mod tests;

const BUS: &str = "/device-tree/arm-io";
const GIC: &str = "/device-tree/arm-io/gic";
const BRIDGE: &str = "/device-tree/arm-io/pcie";

pub fn add_usb_bridge(tree: &mut DeviceTree, frame_pa: u64) -> Result<(), String> {
    const ALIAS: u64 = 1 << 37;
    const SIZE: u64 = 1 << 36;
    const BAD_MAPPING: &str = "Unexpected RP1 or GIC mapping";

    if frame_pa == 0 || frame_pa >= SIZE || !frame_pa.is_multiple_of(4096) {
        return Err("Invalid USB MSI frame".into());
    }
    if tree.contains(BRIDGE) {
        return Err("Duplicate USB bridge".into());
    }
    let ranges = [0, SIZE, SIZE].map(u64::to_le_bytes);
    if tree.get(BUS, "ranges") != Some(ranges.as_flattened()) {
        return Err(BAD_MAPPING.into());
    }
    let mut registers = tree
        .get(GIC, "reg")
        .filter(|reg| reg.len() == 32)
        .ok_or(BAD_MAPPING)?
        .to_vec();
    let parent: [u8; 4] = tree
        .get(GIC, "AAPL,phandle")
        .ok_or(BAD_MAPPING)?
        .try_into()
        .map_err(|_| BAD_MAPPING)?;
    let mut highest = 0;
    for path in tree.paths() {
        if let Some(bytes) = tree.get(path, "AAPL,phandle") {
            let handle = u32::from_le_bytes(bytes.try_into().map_err(|_| "Invalid AAPL,phandle")?);
            highest = highest.max(handle);
        }
    }
    let handle = highest
        .checked_add(1)
        .ok_or("USB bridge phandle overflow")?;

    // The unused ECAM and the GIC MSI region share a read-only descriptor.
    // Only the two RP1 xHCI BARs map actual device registers.
    let frame = [ALIAS + frame_pa, 4096].map(u64::to_le_bytes);
    registers.extend_from_slice(frame.as_flattened());
    let mappings = [0, SIZE, SIZE, ALIAS, 0, SIZE].map(u64::to_le_bytes);
    tree.put(BUS, "ranges", mappings.as_flattened())?;
    tree.put(GIC, "reg", registers)?;
    tree.put(BRIDGE, "compatible", b"pcie,vmapple1\0")?;
    tree.put(BRIDGE, "device_type", b"pci\0")?;
    tree.put_u32(BRIDGE, "AAPL,phandle", handle)?;
    tree.put_u32(BRIDGE, "#address-cells", 3)?;
    tree.put_u32(BRIDGE, "#size-cells", 2)?;
    tree.put(BRIDGE, "reg", frame.as_flattened())?;
    // Stage 1 fills the parent address and length after discovering RP1.
    let mut pci_range = [0; 28];
    pci_range[..4].copy_from_slice(&0x0200_0000u32.to_le_bytes());
    pci_range[4..12].copy_from_slice(&0x4000_0000u64.to_le_bytes());
    tree.put(BRIDGE, "ranges", pci_range)?;
    tree.put(
        BRIDGE,
        "bus-range",
        [0, 8].map(u32::to_le_bytes).as_flattened(),
    )?;
    tree.put(
        BRIDGE,
        "dev-range",
        [0, 255].map(u32::to_le_bytes).as_flattened(),
    )?;
    tree.put_u32(BRIDGE, "interrupt-base", 0x40)?;
    tree.put_u32(BRIDGE, "msi-frame-index", 2)?;
    tree.put(BRIDGE, "device-interrupt-parent", parent)
}
