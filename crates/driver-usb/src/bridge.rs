//! PCI address decoding and BAR routing from drivers/usb/apple_usb_bridge.hpp at 0f46335.
//! Function selection and configuration accesses from the same header at fa7c578.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

const FUNCTIONS: u32 = 2;
const CONFIG_SIZE: u32 = 256;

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

pub fn function_valid(address: Address) -> bool {
    address.bus == 0 && address.function == 0 && address.dev < FUNCTIONS
}

#[repr(C)]
pub struct Access {
    pub count: u32,
    pub value: u32,
}

// A zero count suppresses all native byte accesses and returns value on reads.
// Absent functions read as all ones, including in extended space. A present
// function has no extended capabilities and reads as zero beyond byte 255.
pub fn access(present: bool, reg: u32, width: u32) -> Access {
    if !present {
        let value = if width >= 4 {
            u32::MAX
        } else {
            (1 << (8 * width)) - 1
        };
        return Access { count: 0, value };
    }
    if width > 4 || reg > CONFIG_SIZE - width {
        return Access { count: 0, value: 0 };
    }
    Access {
        count: width,
        value: 0,
    }
}

// The bridge visits bytes in ascending address order, least significant first.
pub fn read(value: u32, byte: u8, index: u8) -> u32 {
    value | u32::from(byte).wrapping_shl(8 * u32::from(index))
}

pub fn write(byte: u8, mask: u8, value: u32, index: u8) -> u8 {
    let incoming = value.wrapping_shr(8 * u32::from(index)) as u8;
    (byte & !mask) | (incoming & mask)
}

// IOPCIFamily can assign the two BARs in either order. The PCI window
// stays fixed while Stage 1 discovers its parent in CPU address space.
pub fn controller(bar: u32) -> i32 {
    const PCI_WINDOW: u32 = 0x4000_0000;
    const BAR_SIZE: u32 = 0x10_0000;
    if !(PCI_WINDOW..PCI_WINDOW + FUNCTIONS * BAR_SIZE).contains(&bar) {
        return -1;
    }
    ((bar - PCI_WINDOW) / BAR_SIZE) as i32
}
