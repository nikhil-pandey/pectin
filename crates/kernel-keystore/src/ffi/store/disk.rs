//! Startup provider binding and primary GPT reads from nvstore_ean.cpp at
//! f5c9d2c5. Only the probe accesses this attachment before publication.
use super::io::Io;
use crate::gpt;
#[cfg(native_nvstore_host)]
use crate::nvstore_host::disk::Disk;
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
#[cfg(not(native_nvstore_host))]
use pectin_driver_storage::apple_block::RawDiskRef as Disk;

#[repr(C)]
pub(super) struct Attachment {
    pub(super) reference: Disk,
    pub(super) bus: u32,
}

const _: () = {
    assert!(size_of::<Attachment>() == 40 && align_of::<Attachment>() == 8);
    assert!(offset_of!(Attachment, reference) == 0 && offset_of!(Attachment, bus) == 32);
};

#[cfg(native_nvstore_host)]
impl Attachment {
    unsafe fn select(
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
    fn partition(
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

/// # Safety
/// The startup probe retains a unique provider chain and lends a separate
/// zero-initialized disk record. The returned label has static lifetime.
// SAFETY: The C++ probe holds the driver, provider and whole media until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_attach(
    provider: *mut c_void,
    driver: *mut c_void,
    whole: *mut c_void,
    out: &mut Attachment,
) -> *const c_char {
    // SAFETY: Probe ownership excludes transfers during device selection.
    unsafe { out.select(provider, driver, whole) }.map_or(core::ptr::null(), CStr::as_ptr)
}

/// # Safety
/// Use only the selected, live attachment. Provide a valid allocator and
/// exclusive LBA outputs disjoint from the root UUID and disk record.
// SAFETY: The probe owns these locals and keeps the IO table stable.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_partition(
    io: &Io,
    disk: &Attachment,
    root: &[u8; 16],
    first: &mut u64,
    last: &mut u64,
) -> *const c_char {
    disk.partition(io, root, first, last)
        .err()
        .map_or(core::ptr::null(), CStr::as_ptr)
}
