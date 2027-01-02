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

// The startup archive supplies the pin-controller ABI for native callers
// and publishes the board facts directly. SD needs only the shared GPIO.
#[cfg(feature = "board")]
mod ffi;
#[cfg(all(feature = "board", target_os = "none"))]
mod firmware;
#[cfg(all(feature = "board", any(test, target_os = "none")))]
mod identity;
#[cfg(all(feature = "board", target_os = "none"))]
mod sysinfo;

#[cfg(all(feature = "board", target_os = "none"))]
pub use sysinfo::publish;
