//! Monitor discovery, display modes, HDMI link programming and scanout on BCM2712.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod ddc;
mod edid;
mod edid_ffi;
mod hdr;
mod hotplug;
mod link;
mod link_ffi;
mod modes;
mod monitor_ffi;
mod scanout;
mod scanout_ffi;
mod storage;
mod storage_ffi;

#[cfg(test)]
mod tests;
