//! Startup provider binding and primary GPT reads from nvstore_ean.cpp at
//! f5c9d2c5. Only the probe accesses this attachment before publication.
use super::io::Io;
use crate::gpt;
#[cfg(native_nvstore_host)]
use crate::nvstore_host::disk::Disk;
use core::ffi::CStr;
#[cfg(native_nvstore_host)]
use core::ffi::c_void;
#[cfg(not(native_nvstore_host))]
use pectin_driver_storage::apple_block::RawDiskRef as Disk;

pub(super) struct Attachment {
    pub(super) reference: Disk,
    #[cfg(not(native_nvstore_host))]
    pub(super) bus: u32,
}

impl Attachment {
    pub(super) const EMPTY: Self = Self {
        // SAFETY: The controller and simulation records contain only integers.
        reference: unsafe { core::mem::zeroed() },
        #[cfg(not(native_nvstore_host))]
        bus: 0,
    };
}

#[cfg(native_nvstore_host)]
impl Attachment {
    pub(super) unsafe fn select(
        &mut self,
        provider: *mut c_void,
        driver: *mut c_void,
        whole: *mut c_void,
    ) -> Option<&'static CStr> {
        crate::nvstore_host::disk::select(provider, driver, whole, &mut self.reference)
    }

    pub(super) unsafe fn read(&self, lba: u64, count: u32, data: *mut u8) -> bool {
        // SAFETY: The caller provides count whole writable sectors.
        unsafe { self.reference.read(lba, count, data.cast()) }
    }

    pub(super) unsafe fn write_sync(&self, lba: u64, count: u32, data: *const u8) -> bool {
        // SAFETY: The caller retains count readable sectors through the flush.
        unsafe { self.reference.write(lba, count, data) && self.reference.sync() }
    }
}

impl Attachment {
    pub(super) fn partition(
        &self,
        io: &Io,
        root: &[u8; 16],
        first: &mut u64,
        last: &mut u64,
    ) -> Result<(), &'static CStr> {
        let size = self.reference.block_size;
        let blocks = self.reference.total_blocks;
        if !gpt::geometry(size, blocks) {
            return Err(c"unsupported startup disk geometry");
        }
        let mut header = io
            .buffer(size as usize)
            .ok_or(c"out of memory reading startup GPT")?;
        let bytes = header.blocks(self, 1, 1).ok_or(gpt::INVALID)?;
        let table = gpt::header(bytes, blocks).ok_or(gpt::INVALID)?;
        // The header bounds the allocation to the rounded number of blocks.
        // Only the declared entry bytes participate in the table checksum.
        let mut entries = io
            .buffer(table.blocks as usize * size as usize)
            .ok_or(gpt::INVALID)?;
        let data = entries
            .blocks(self, table.lba, table.blocks)
            .ok_or(gpt::INVALID)?;
        let prefix = data.get(..table.bytes as usize).ok_or(gpt::INVALID)?;
        gpt::find_store_partition(&table, prefix, size, root, first, last)
    }
}
