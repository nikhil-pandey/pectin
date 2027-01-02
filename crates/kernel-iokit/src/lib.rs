//! Kernel registration, logging, page ranges, DMA buffers and scanout storage.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(feature = "native")]
mod class;
mod dma;
#[cfg(feature = "native")]
mod ffi;
mod mmio;
#[cfg(all(feature = "native", target_arch = "aarch64", target_os = "none"))]
mod registration;
mod segment;
mod storage;
mod storage_ffi;
mod table;

// Driver dependencies use the Rust interfaces directly. The kernel archive
// alone supplies registration, native entry points and the panic handler.
pub use mmio::Mapping;
pub use segment::physical_segment;
pub use storage_ffi::{DeviceDmaRegion, Operations, UncachedDmaRegion};
pub use table::duplicate as clone_vtable;
