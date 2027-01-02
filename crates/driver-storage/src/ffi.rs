//! Block-transfer alignment for the native NVMe driver.
#![allow(unsafe_code, reason = "NVMe C linkage")]
use pectin_driver_block::block;

// SAFETY: Only scalar request fields cross the interface.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_storage_direct(address: u64, write: bool) -> bool {
    block::direct(address, write)
}
