//! Firmware tree access and shared BCM2712 policy.
#![no_std]
#![forbid(unsafe_code)]

use core::ffi::CStr;

mod fdt;
pub mod radio;
pub mod usb;
pub use fdt::{FDT_MAX, property};
/// A bounded borrow of the immutable Stage 1 firmware copy.
#[derive(Clone, Copy)]
pub struct Tree<'tree>(&'tree [u8]);

impl<'tree> Tree<'tree> {
    pub fn from_bytes(bytes: &'tree [u8]) -> Option<Self> {
        fdt::FDT_SIZE.contains(&bytes.len()).then_some(Self(bytes))
    }

    pub fn bytes(&self) -> &'tree [u8] {
        self.0
    }
}

impl Properties for Tree<'_> {
    #[inline(always)]
    fn get(&self, node: &CStr, key: &CStr) -> Option<&[u8]> {
        property(self.bytes(), node.to_bytes(), key.to_bytes())
    }
}

/// Borrow property values from a firmware tree without exposing its backing storage.
pub trait Properties {
    fn get(&self, node: &CStr, key: &CStr) -> Option<&[u8]>;

    /// Match every byte, including the final NUL and any embedded separators.
    #[inline(always)]
    fn text(&self, node: &CStr, key: &CStr, expected: &[u8]) -> bool {
        self.get(node, key) == Some(expected)
    }

    #[inline(always)]
    fn cells(&self, node: &CStr, key: &CStr, expected: &[u32]) -> bool {
        self.get(node, key)
            .is_some_and(|bytes| cells(bytes, expected))
    }

    #[inline(always)]
    fn ph(&self, node: &CStr) -> u32 {
        match self.get(node, c"phandle") {
            Some([a, b, c, d]) => match u32::from_be_bytes([*a, *b, *c, *d]) {
                u32::MAX => 0,
                handle => handle,
            },
            _ => 0,
        }
    }

    #[inline(always)]
    fn enabled(&self, node: &CStr) -> bool {
        matches!(self.get(node, c"status"), None | Some(b"okay\0" | b"ok\0"))
    }
}

/// Compare a whole property or one tuple in a longer list of big-endian cells.
#[inline(always)]
pub fn cells(bytes: &[u8], expected: &[u32]) -> bool {
    let (words, tail) = bytes.as_chunks::<4>();
    tail.is_empty()
        && words
            .iter()
            .map(|word| u32::from_be_bytes(*word))
            .eq(expected.iter().copied())
}

/// VideoCore clock hysteresis shared by the mailbox and the RP1 fan controller.
/// Enter at 82 °C and leave at 72 °C. Both callers supply millidegrees Celsius.
#[inline(always)]
pub fn clock_throttled(hot: bool, milli_c: u32) -> bool {
    if hot {
        milli_c > 72_000
    } else {
        milli_c >= 82_000
    }
}
