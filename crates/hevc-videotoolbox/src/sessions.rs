//! Native sample, kernel, software session and pixel conversion comparisons.
//! The engine and its decoder dependencies have their own Rust workload.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(target_arch = "aarch64")]
#[allow(dead_code, reason = "SAND uses only the plane and frame layouts")]
mod engine_client;
#[allow(dead_code, reason = "the engine owns the replay queue")]
mod ffi;
mod framework;
mod kept;
mod kern_ffi;
mod kern_v3d;
#[cfg(target_arch = "aarch64")]
mod neon;
mod platform;
mod sample_abi;
#[cfg(target_arch = "aarch64")]
mod sand;
#[cfg(target_arch = "aarch64")]
mod sand_ffi;
mod software;
mod threads;
