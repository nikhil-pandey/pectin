//! BCM2712 board identity and shared always-on GPIO access.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

pub mod aon;

/// Select the smaller D0 pin controller from the model and PCB fields.
/// Like platform.hpp, this also accepts a revision without the new-format bit.
pub fn is_d0(revision: u32) -> bool {
    match (revision >> 4) & 0xff {
        0x17 => revision & 0xf != 0, // Pi 5 revision 1.1 and later
        0x18..=0x1a => true,         // CM5, Pi 500 and CM5 Lite
        _ => false,
    }
}

// The LED and SD drivers link only the shared Rust GPIO code. The board
// archive supplies the native identity entry points and its own panic trap.
#[cfg(feature = "board")]
mod ffi;
#[cfg(feature = "board")]
mod firmware;
#[cfg(feature = "board")]
mod identity;
