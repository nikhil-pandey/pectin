//! Compressed sample replay and VideoToolbox pixel buffers.

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod ffi;
mod kept;

// The Metal bundle includes the video provider only in its ARM slices.
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "aarch64")]
mod sand;
#[cfg(target_arch = "aarch64")]
mod sand_ffi;
