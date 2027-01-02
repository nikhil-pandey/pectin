//! Kernel registration, logging, page ranges, DMA buffers and scanout storage.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod dma;
mod ffi;
#[cfg(all(target_arch = "aarch64", target_os = "none"))]
mod registration;
mod storage;
mod storage_ffi;
