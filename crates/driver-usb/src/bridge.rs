//! PCI address decoding and BAR routing from drivers/usb/apple_usb_bridge.hpp at 0f46335.
//! Function selection and configuration accesses from the same header at fa7c578.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

const FUNCTIONS: usize = 2;
const CONFIG_SIZE: usize = 256;

struct Address {
    bus: u32,
    dev: u32,
    function: u32,
    reg: usize,
}

fn decode(space: u32, offset: u32) -> Address {
    Address {
        bus: (space >> 16) & 0xff,
        dev: (space >> 11) & 0x1f,
        function: (space >> 8) & 7,
        reg: (((space >> 16) & 0xf00) | (offset & 0xff)) as usize,
    }
}

impl Address {
    // A present function has no extended capabilities. Suppress the entire
    // access if it would cross the end of its 256-byte configuration space.
    fn bytes<'a, T>(&self, config: &'a [T; CONFIG_SIZE], width: u32) -> &'a [T] {
        if width > 4 {
            return &[];
        }
        config
            .get(self.reg..self.reg + width as usize)
            .unwrap_or_default()
    }
}

// C++ initializes and owns the two functions. PCI callbacks share them, so
// each operation accesses only the selected bytes, without an exclusive borrow.
// Relaxed byte operations do not make a multi-byte transfer or update atomic.
#[repr(C)]
pub struct Bridge {
    functions: [[AtomicU8; CONFIG_SIZE]; FUNCTIONS],
}

const _: () = assert!(core::mem::offset_of!(Bridge, functions) == 0);

fn read_bytes(bytes: &[AtomicU8]) -> u32 {
    let mut value = 0;
    for (index, byte) in bytes.iter().enumerate() {
        value |= u32::from(byte.load(Relaxed)) << (8 * index);
    }
    value
}

impl Bridge {
    fn function_at(&self, address: &Address) -> Option<&[AtomicU8; CONFIG_SIZE]> {
        if address.bus != 0 || address.function != 0 {
            return None;
        }
        self.functions.get(address.dev as usize)
    }

    pub fn read(&self, space: u32, offset: u32, width: u32) -> u32 {
        let address = decode(space, offset);
        let Some(function) = self.function_at(&address) else {
            // Absent functions read as all ones, including in extended space.
            return if width >= 4 {
                u32::MAX
            } else {
                (1 << (8 * width)) - 1
            };
        };
        read_bytes(address.bytes(function, width))
    }

    pub fn write(&self, mask: &[u8; CONFIG_SIZE], space: u32, offset: u32, width: u32, value: u32) {
        let address = decode(space, offset);
        let Some(function) = self.function_at(&address) else {
            return;
        };
        let bytes = address.bytes(function, width);
        let masks = address.bytes(mask, width);
        for (index, (byte, &mask)) in bytes.iter().zip(masks).enumerate() {
            let incoming = (value >> (8 * index)) as u8;
            let current = byte.load(Relaxed);
            byte.store((current & !mask) | (incoming & mask), Relaxed);
        }
    }

    // IOPCIFamily can assign the two BARs in either order. The PCI window
    // stays fixed while Stage 1 discovers its parent in CPU address space.
    pub fn controller(&self, device: u32) -> i32 {
        const PCI_WINDOW: u32 = 0x4000_0000;
        const BAR_SIZE: u32 = 0x10_0000;
        let Some(function) = self.functions.get(device as usize) else {
            return -1;
        };
        let bar = read_bytes(&function[0x10..0x14]);
        if !(PCI_WINDOW..PCI_WINDOW + FUNCTIONS as u32 * BAR_SIZE).contains(&bar) {
            return -1;
        }
        ((bar - PCI_WINDOW) / BAR_SIZE) as i32
    }

    pub fn controller_for_space(&self, space: u32) -> i32 {
        let address = decode(space, 0);
        let controller = self.controller(address.dev);
        if address.bus != 0 || address.function != 0 {
            return -1;
        }
        controller
    }
}

#[cfg(test)]
mod tests;
