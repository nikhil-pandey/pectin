//! Page ranges, contiguous DMA buffers and scanout storage.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod dma;
mod ffi;
mod storage;
mod storage_ffi;
