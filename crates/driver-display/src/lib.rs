//! Monitor discovery, display modes, HDMI link programming and scanout on BCM2712.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(feature = "native")]
mod ddc;
#[cfg(feature = "native")]
mod edid;
#[cfg(feature = "native")]
mod edid_ffi;
#[cfg(feature = "native")]
mod hdr;
#[cfg(feature = "native")]
mod hotplug;
#[cfg(feature = "native")]
mod kpi;
#[cfg(feature = "native")]
mod link;
#[cfg(feature = "native")]
mod link_ffi;
#[cfg(feature = "native")]
mod modes;
#[cfg(feature = "native")]
mod monitor_ffi;
#[cfg(feature = "native")]
mod scanout;
#[cfg(feature = "native")]
mod scanout_ffi;

#[cfg(test)]
#[cfg(feature = "native")]
mod tests;

#[cfg(feature = "native")]
pub use scanout::stats;
#[cfg(not(feature = "native"))]
#[path = "scanout/stats.rs"]
pub mod stats;
