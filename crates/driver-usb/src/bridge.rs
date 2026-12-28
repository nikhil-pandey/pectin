//! PCI address decoding and BAR routing from drivers/usb/apple_usb_bridge.hpp at 0f46335.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

#[repr(C)]
pub struct Address {
    pub bus: u32,
    pub dev: u32,
    pub function: u32,
    pub reg: u32,
}

pub fn decode(space: u32, offset: u32) -> Address {
    Address {
        bus: (space >> 16) & 0xff,
        dev: (space >> 11) & 0x1f,
        function: (space >> 8) & 7,
        reg: ((space >> 16) & 0xf00) | (offset & 0xff),
    }
}

// IOPCIFamily can assign the two BARs in either order. The PCI window
// stays fixed while Stage 1 discovers its parent in CPU address space.
pub fn controller(bar: u32) -> i32 {
    const PCI_WINDOW: u32 = 0x4000_0000;
    const BAR_SIZE: u32 = 0x10_0000;
    const FUNCTIONS: u32 = 2;

    if !(PCI_WINDOW..PCI_WINDOW + FUNCTIONS * BAR_SIZE).contains(&bar) {
        return -1;
    }
    ((bar - PCI_WINDOW) / BAR_SIZE) as i32
}
