//! Kernel registration, logging, page ranges, DMA buffers and scanout storage.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(feature = "registration")]
mod arguments;
#[cfg(feature = "registration")]
pub use arguments::ExternalMethodArguments;
#[cfg(any(feature = "native", feature = "registration"))]
pub mod class;
mod dma;
#[cfg(feature = "native")]
mod ffi;
#[cfg(all(not(target_os = "none"), feature = "registration"))]
mod host_log;
#[cfg(all(not(target_os = "none"), feature = "registration"))]
pub use host_log::log_words;
mod lifetime_mutex;
mod mmio;
#[cfg(any(feature = "registration", all(feature = "native", target_os = "none")))]
mod registration;
mod segment;
#[cfg(feature = "registration")]
pub mod service;
mod storage;
mod storage_ffi;
mod table;
mod timer;

// Driver dependencies use the Rust interfaces directly. The kernel archive
// alone supplies native entry points and the panic handler.
pub use lifetime_mutex::{LifetimeMutex, LockGuard};
pub use mmio::Mapping;
#[cfg(all(target_os = "none", any(feature = "native", feature = "registration")))]
pub use registration::log_words;
#[cfg(any(feature = "registration", all(feature = "native", target_os = "none")))]
pub use registration::{log_word, with_module};
#[cfg(feature = "registration")]
pub use registration::{with_module_handle, with_required_module};
pub use segment::physical_segment;
pub use storage_ffi::{DeviceDmaRegion, Operations, ScanoutStorage, UncachedDmaRegion};
pub use table::duplicate as clone_vtable;
pub use timer::delay_us;
