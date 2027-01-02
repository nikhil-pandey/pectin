//! Firmware interrupt maps from rp1_interrupts.hpp at fa7c578 and board
//! settings from drivers/storage/boot_device.cpp at 34b513bf.
#![forbid(unsafe_code)]

pub mod header;

use core::ffi::CStr;
use pectin_platform_firmware::{Properties, cells};

use crate::msi::{MESSAGE_ADDRESS, MIP_BASE, MIP_SIZE, MIP1_BASE, VECTOR_COUNT};
use crate::pcie;

const PCIE2: &CStr = c"/axi/pcie@1000120000";
const RP1: &CStr = c"/axi/pcie@1000120000/rp1";
const ADDRESS_HIGH: u32 = (MESSAGE_ADDRESS >> 32) as u32;
const ADDRESS_LOW: u32 = MESSAGE_ADDRESS as u32;

#[repr(C)]
pub struct BoardSettings {
    pub pcie1_speed: u32,
    pub have_rtc_charge: bool,
    pub rtc_charge_uv: u32,
}

pub fn board_settings(tree: &impl Properties) -> BoardSettings {
    let pcie1_speed = pcie::link_speed(tree.get(c"/axi/pcie@1000110000", c"max-link-speed"));
    let rtc = c"/soc@107c000000/rpi_rtc";
    let charge: Option<&[u8; 4]> = tree
        .get(rtc, c"trickle-charge-microvolt")
        .and_then(|bytes| bytes.try_into().ok())
        .filter(|_| tree.text(rtc, c"compatible", b"raspberrypi,rpi-rtc\0"));
    BoardSettings {
        pcie1_speed,
        // A zero setting explicitly disables charging. A missing property
        // leaves the firmware setting alone.
        have_rtc_charge: charge.is_some(),
        rtc_charge_uv: charge.map_or(0, |bytes| u32::from_be_bytes(*bytes)),
    }
}

fn mip_registers(tree: &impl Properties, mip: &CStr, base: u64) -> bool {
    tree.cells(
        mip,
        c"reg",
        &[
            (base >> 32) as u32,
            base as u32,
            0,
            MIP_SIZE,
            ADDRESS_HIGH,
            ADDRESS_LOW,
            0,
            0x1000,
        ],
    )
}

pub fn supports_msi(tree: &impl Properties) -> bool {
    let mip = c"/axi/msi-controller@1000130000";
    let gic = tree.ph(c"/soc@107c000000/interrupt-controller@7fff9000");
    let ranges = tree.get(PCIE2, c"dma-ranges").unwrap_or_default();
    let parent = tree.ph(mip);
    if gic == 0
        || parent == 0
        || !tree.enabled(mip)
        || !tree.text(mip, c"compatible", b"brcm,bcm2712-mip\0")
        || !tree.cells(PCIE2, c"msi-parent", &[parent])
        || !mip_registers(tree, mip, MIP_BASE)
        || !tree.cells(mip, c"msi-ranges", &[gic, 0, 128, 1, VECTOR_COUNT])
        || !tree.cells(mip, c"brcm,msi-offset", &[0])
    {
        return false;
    }
    let (windows, _) = ranges.as_chunks::<28>();
    windows.iter().any(|tuple| {
        cells(
            tuple,
            &[
                0x3000000,
                ADDRESS_HIGH,
                ADDRESS_LOW,
                (MIP_BASE >> 32) as u32,
                MIP_BASE as u32,
                0,
                0x1000,
            ],
        )
    })
}

// The NVMe driver brings PCIe1 up itself, regardless of its firmware status.
pub fn pcie1_msi(tree: &impl Properties) -> bool {
    let pcie = c"/axi/pcie@1000110000";
    let mip = c"/axi/msi-controller@1000131000";
    let ranges = tree.get(mip, c"msi-ranges").unwrap_or_default();
    let parent = tree.ph(mip);
    tree.text(pcie, c"compatible", b"brcm,bcm2712-pcie\0")
        && parent != 0
        && tree.cells(pcie, c"msi-parent", &[parent])
        && tree.enabled(mip)
        && tree.text(mip, c"compatible", b"brcm,bcm2712-mip\0")
        && mip_registers(tree, mip, MIP1_BASE)
        && tree.cells(mip, c"brcm,msi-offset", &[8])
        && ranges.len() == 20
        && cells(&ranges[4..], &[0, 247, 1, 8])
}

fn interrupt_parent(tree: &impl Properties) -> bool {
    tree.enabled(RP1) && tree.ph(RP1) != 0 && tree.cells(RP1, c"interrupt-parent", &[tree.ph(RP1)])
}

pub fn eth_interrupt(tree: &impl Properties) -> bool {
    let node = c"/axi/pcie@1000120000/rp1/ethernet@100000";
    supports_msi(tree)
        && interrupt_parent(tree)
        && tree.enabled(node)
        && tree.text(node, c"compatible", b"raspberrypi,rp1-gem\0cdns,macb\0")
        && tree.cells(node, c"interrupts", &[6, 4])
}

pub const USB_NODES: [&CStr; 2] = [
    c"/axi/pcie@1000120000/rp1/usb@200000",
    c"/axi/pcie@1000120000/rp1/usb@300000",
];

pub fn usb_interrupts(tree: &impl Properties) -> u32 {
    if !supports_msi(tree) || !tree.enabled(PCIE2) || !interrupt_parent(tree) {
        return 0;
    }
    let host = |node: &CStr, address, line| {
        tree.enabled(node)
            && tree.text(node, c"compatible", b"snps,dwc3\0")
            && tree.text(node, c"dr_mode", b"host\0")
            && tree.cells(node, c"reg", &[0xc0, address, 0, 0x100000])
            && tree.cells(node, c"interrupts", &[line, 1])
    };
    let first = host(USB_NODES[0], 0x40200000, 31);
    let second = host(USB_NODES[1], 0x40300000, 36);
    u32::from(first) | (u32::from(second) << 1)
}
