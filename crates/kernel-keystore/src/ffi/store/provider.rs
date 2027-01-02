//! Synchronous raw storage operations. The SD and NVMe controllers remain
//! native. The Apple block provider is linked as a Rust library.
use super::disk::Attachment;
use core::ffi::{CStr, c_void};
use pectin_driver_storage::apple_block::{self, RawDiskRef};

const NVME: u32 = 1;
const SD: u32 = 2;
const USB: u32 = 3;

// SAFETY: The declarations in nvme_bcm2712.hpp and sdhci_bcm2712.hpp
// take a reference to the checked 32-byte disk record. Transfers are
// synchronous and validate the attachment generation before use.
unsafe extern "C" {
    fn pectin_storage_nvme_open(provider: *const c_void, disk: &mut RawDiskRef) -> bool;
    fn pectin_storage_nvme_read(disk: &RawDiskRef, lba: u64, count: u32, data: *mut u8) -> bool;
    fn pectin_storage_nvme_write(disk: &RawDiskRef, lba: u64, count: u32, data: *const u8) -> bool;
    fn pectin_storage_nvme_sync(disk: &RawDiskRef) -> bool;

    fn pectin_storage_sd_open(provider: *const c_void, disk: &mut RawDiskRef) -> bool;
    fn pectin_storage_sd_read(disk: &RawDiskRef, lba: u64, count: u32, data: *mut u8) -> bool;
    fn pectin_storage_sd_write(disk: &RawDiskRef, lba: u64, count: u32, data: *const u8) -> bool;
    fn pectin_storage_sd_sync(disk: &RawDiskRef) -> bool;
}

impl Attachment {
    pub(super) unsafe fn select(
        &mut self,
        provider: *mut c_void,
        driver: *mut c_void,
        whole: *mut c_void,
    ) -> Option<&'static CStr> {
        // SAFETY: The startup probe retains all three registry objects
        // and owns this disk reference exclusively until publication.
        let (bus, name) = unsafe {
            if pectin_storage_nvme_open(provider, &mut self.reference) {
                (NVME, c"NVMe")
            } else if pectin_storage_sd_open(provider, &mut self.reference) {
                (SD, c"SD")
            } else if apple_block::open(driver, whole, &mut self.reference) {
                (USB, c"USB")
            } else {
                return None;
            }
        };
        self.bus = bus;
        Some(name)
    }

    pub(super) unsafe fn read(&self, lba: u64, count: u32, data: *mut u8) -> bool {
        let disk = &self.reference;
        // SAFETY: The probe or lock protects the attachment and the caller
        // lends count complete writable sectors until the transfer returns.
        unsafe {
            match self.bus {
                NVME => pectin_storage_nvme_read(disk, lba, count, data),
                SD => pectin_storage_sd_read(disk, lba, count, data),
                USB => apple_block::read(disk, lba, count, data.cast()),
                _ => false,
            }
        }
    }

    pub(super) unsafe fn write_sync(&self, lba: u64, count: u32, data: *const u8) -> bool {
        let disk = &self.reference;
        // SAFETY: The IO lock prevents concurrent transfer or replacement.
        // The caller retains all count readable sectors through completion.
        unsafe {
            match self.bus {
                NVME => {
                    pectin_storage_nvme_write(disk, lba, count, data)
                        && pectin_storage_nvme_sync(disk)
                }
                SD => {
                    pectin_storage_sd_write(disk, lba, count, data) && pectin_storage_sd_sync(disk)
                }
                USB => apple_block::write(disk, lba, count, data.cast()) && apple_block::sync(disk),
                _ => false,
            }
        }
    }
}
