//! Firmware observations only. The engine separately establishes exclusive
//! ownership of the decoder, clocks, interrupt and translation tables.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use pectin_platform_firmware::{Properties, Tree};

pub const ISP: &CStr = c"/axi/pisp_be@880000";
pub const MMU2: &CStr = c"/axi/iommu@5100";
pub const CLOCKS: &CStr = c"/soc@107c000000/firmware/clocks";
pub const CODEC: &[u8] = b"brcm,bcm2712-hevc-dec\0raspberrypi,hevc-dec\0";

const AXI: &CStr = c"/axi";
const DECODER: &CStr = c"/axi/codec@800000";
const GIC: &CStr = c"/soc@107c000000/interrupt-controller@7fff9000";
const CACHE: &CStr = c"/axi/iommuc@5b00";
const MMU4: &CStr = c"/axi/iommu@5200";
const MMU5: &CStr = c"/axi/iommu@5280";
const WINDOWS: &[u32] = &[
    0, 0, 0, 0, 16, 0, 16, 0, 16, 0, 1, 0, 20, 0, 20, 0, 4, 0, 24, 0, 24, 0, 4, 0, 28, 0, 28, 0, 4,
    0,
];

fn mmu(tree: &Tree<'_>, node: &CStr, offset: u32, cache: u32) -> bool {
    cache != 0
        && tree.ph(node) != 0
        && tree.enabled(node)
        && tree.get(node, c"compatible") == Some(b"brcm,bcm2712-iommu\0")
        && tree.cells(node, c"reg", &[16, offset, 0, 128])
        && tree.cells(node, c"#iommu-cells", &[0])
        && tree.cells(node, c"cache", &[cache])
}

pub fn observe(tree: &Tree<'_>) -> u32 {
    // The chip terminates the compatible list. Require a preceding board entry.
    if !tree
        .get(c"", c"compatible")
        .is_some_and(|s| s.ends_with(b"\0brcm,bcm2712\0"))
    {
        return 0;
    }
    let mut mask = 1;
    if tree.enabled(c"")
        && tree.enabled(AXI)
        && tree.get(AXI, c"compatible") == Some(b"simple-bus\0")
        && tree.cells(c"", c"#address-cells", &[2])
        && tree.cells(c"", c"#size-cells", &[2])
        && tree.cells(AXI, c"#address-cells", &[2])
        && tree.cells(AXI, c"#size-cells", &[2])
        && tree.cells(AXI, c"ranges", WINDOWS)
        && tree.cells(AXI, c"dma-ranges", WINDOWS)
    {
        mask |= 2;
    }
    if tree.get(DECODER, c"compatible") == Some(CODEC) {
        mask |= 4;
        if tree.enabled(DECODER) {
            mask |= 8;
        }
    }
    if tree.get(DECODER, c"reg-names") == Some(b"hevc\0intc\0")
        && tree.cells(
            DECODER,
            c"reg",
            &[16, 0x800000, 0, 65536, 16, 0x840000, 0, 4096],
        )
    {
        mask |= 16;
    }
    let gic = tree.ph(GIC);
    if gic != 0
        && tree.enabled(GIC)
        && tree.get(GIC, c"compatible") == Some(b"arm,gic-400\0")
        && tree.get(GIC, c"interrupt-controller") == Some(&[])
        && tree.cells(GIC, c"#interrupt-cells", &[3])
        && tree.cells(c"", c"interrupt-parent", &[gic])
        && tree.get(AXI, c"interrupt-parent").is_none()
        && tree.get(AXI, c"interrupts-extended").is_none()
        && tree.get(DECODER, c"interrupt-parent").is_none()
        && tree.get(DECODER, c"interrupts-extended").is_none()
        && tree.cells(DECODER, c"interrupts", &[0, 98, 4])
    {
        mask |= 32;
    }
    let clocks = tree.ph(CLOCKS);
    if clocks != 0
        && tree.enabled(CLOCKS)
        && tree.get(CLOCKS, c"compatible") == Some(b"raspberrypi,firmware-clocks\0")
        && tree.cells(CLOCKS, c"#clock-cells", &[1])
        && tree.get(DECODER, c"clock-names") == Some(b"hevc\0")
        && tree.cells(DECODER, c"clocks", &[clocks, 11])
    {
        mask |= 64;
    }
    let cache = tree.ph(CACHE);
    let mmu2 = tree.ph(MMU2);
    if mmu(tree, MMU2, 0x5100, cache)
        && tree.cells(DECODER, c"iommus", &[mmu2])
        && tree.cells(MMU2, c"aperture-size", &[1, 0])
        && tree.get(MMU2, c"dma-iova-offset").is_none()
        && tree.get(MMU2, c"aperture-base").is_none()
    {
        mask |= 128;
    }
    if cache != 0
        && tree.enabled(CACHE)
        && tree.get(CACHE, c"compatible") == Some(b"brcm,bcm2712-iommuc\0")
        && tree.cells(CACHE, c"reg", &[16, 0x5b00, 0, 128])
        && mmu(tree, MMU4, 0x5200, cache)
        && mmu(tree, MMU5, 0x5280, cache)
    {
        mask |= 256;
    }
    if mmu2 != 0
        && tree.get(ISP, c"compatible") == Some(b"raspberrypi,pispbe\0")
        && tree.cells(ISP, c"iommus", &[mmu2])
    {
        mask |= 512;
        if tree.enabled(ISP) {
            mask |= 1024;
        }
    }
    let handles = [mmu2, tree.ph(MMU4), tree.ph(MMU5), cache, clocks, gic];
    if handles
        .iter()
        .enumerate()
        .all(|(i, &h)| h != 0 && !handles[..i].contains(&h))
    {
        mask |= 2048;
    }
    for (key, bit) in [
        (c"power-domains", 4096),
        (c"resets", 8192),
        (c"dma-coherent", 16384),
    ] {
        if tree.get(DECODER, key).is_some() || tree.get(AXI, key).is_some() {
            mask |= bit;
        }
    }
    mask
}
