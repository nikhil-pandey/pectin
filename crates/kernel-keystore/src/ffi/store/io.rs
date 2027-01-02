//! Synchronous I/O under the EAN lock. Page writes include the provider
//! flush. Only a complete read makes an allocation readable.
use super::disk::Attachment;
use super::sys;
use super::{Image, MetaPage, PAGE_SIZE};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

pub(super) type Descriptor = *mut c_void;

pub(super) struct Io {
    disk: Attachment,
    first_lba: u64,
    blocks_per_page: u32,
}

// Keep these transfers byte-wise, as in vma2_kpi.hpp. A bulk operation
// can pull in a compiler helper that clobbers the reserved x18 register.
unsafe fn copy(dst: *mut u8, src: *const u8, len: usize) {
    // SAFETY: Each caller supplies initialized, disjoint ranges of len bytes.
    unsafe {
        for i in 0..len {
            dst.add(i).write_volatile(src.add(i).read());
        }
    }
}

pub(super) unsafe fn zero(dst: *mut u8, len: usize) {
    // SAFETY: The caller lends the complete allocation exclusively.
    unsafe {
        for i in 0..len {
            dst.add(i).write_volatile(0);
        }
    }
}

/// A temporary IOMallocData buffer. Successful image publication transfers
/// ownership to the store. Failed transactions release only the new buffer.
pub(super) struct Buffer<'a> {
    io: &'a Io,
    data: NonNull<u8>,
    len: usize,
}

impl Io {
    pub(super) const EMPTY: Self = Self {
        disk: Attachment::EMPTY,
        first_lba: 0,
        blocks_per_page: 0,
    };

    pub(super) fn bind(&mut self, disk: &Attachment, first: u64) {
        // Successful GPT validation restricts the block size to 512 or 4096.
        self.blocks_per_page = if disk.reference.block_size == 512 {
            8
        } else {
            1
        };
        self.first_lba = first;
        // Copy the initialized fields only. Moving the padded controller
        // record as a whole pulls in a memcpy that uses XNU's reserved x18.
        let source = &disk.reference;
        let out = &mut self.disk.reference;
        out.index = source.index;
        out.generation = source.generation;
        out.block_size = source.block_size;
        out.total_blocks = source.total_blocks;
        out.vendor = source.vendor;
        out.product = source.product;
        #[cfg(not(native_nvstore_host))]
        {
            self.disk.bus = disk.bus;
        }
    }

    fn location(&self, page: u32, count: u32) -> (u64, u32) {
        // The validated GPT extent covers both metadata pages and every slot.
        let offset = u64::from(page) * u64::from(self.blocks_per_page);
        (
            self.first_lba.wrapping_add(offset),
            count.wrapping_mul(self.blocks_per_page),
        )
    }

    unsafe fn write_sync(&self, page: u32, count: u32, data: *const u8) -> bool {
        let (lba, blocks) = self.location(page, count);
        // SAFETY: The lock retains the checked attachment and source pages
        // until the selected provider completes both operations.
        unsafe { self.disk.write_sync(lba, blocks, data) }
    }

    pub(super) fn buffer(&self, len: usize) -> Option<Buffer<'_>> {
        // SAFETY: A successful allocation owns len writable bytes.
        let raw = unsafe { sys::allocate(len) }.cast();
        Some(Buffer {
            io: self,
            data: NonNull::new(raw)?,
            len,
        })
    }

    unsafe fn free(&self, data: *mut u8, len: usize) {
        // SAFETY: Return a live allocation once with its original length.
        unsafe {
            sys::deallocate(data.cast(), len);
        }
    }

    pub(super) fn release_image(&self, image: Image) {
        // SAFETY: The store relinquishes a loaded or superseded active image.
        unsafe { self.free(image.data, image.fields.length as usize) }
    }

    pub(super) fn fail(&self) {
        super::publication::failed();
    }

    pub(super) fn write_image(&self, image: Image) -> bool {
        // SAFETY: Only initialized complete pages enter a proposed active image.
        unsafe {
            self.write_sync(
                image.first_page(),
                image.fields.length / PAGE_SIZE,
                image.data,
            )
        }
    }

    /// Copy the shallow snapshot without pulling in the toolchain's memcpy.
    pub(super) fn snapshot<'a>(
        &self,
        from: &super::Images,
        to: &'a mut MaybeUninit<super::Images>,
    ) -> &'a mut super::Images {
        // SAFETY: The aligned destination is disjoint, covers the entire record
        // and becomes a shallow copy. Neither set drops the shared data pointers.
        unsafe {
            copy(
                to.as_mut_ptr().cast(),
                core::ptr::from_ref(from).cast(),
                size_of::<super::Images>(),
            );
            to.assume_init_mut()
        }
    }

    pub(super) fn publish(&self, from: &super::Images, to: &mut super::Images) {
        // SAFETY: The initialized snapshot and permanent set are disjoint.
        unsafe {
            copy(
                core::ptr::from_mut(to).cast(),
                core::ptr::from_ref(from).cast(),
                size_of::<super::Images>(),
            )
        };
    }

    pub(super) unsafe fn deliver(
        &self,
        image: Image,
        dst: *mut u8,
        descriptor: Descriptor,
        bytes: u32,
        padding: u32,
    ) -> bool {
        if !dst.is_null() {
            // SAFETY: The caller lends the complete destination. The read plan
            // bounds bytes by the image and bytes + padding by the output.
            unsafe {
                copy(dst, image.data, bytes as usize);
                if padding != 0 {
                    zero(dst.add(bytes as usize), padding as usize);
                }
            }
            return true;
        }
        #[cfg(native_nvstore_host)]
        {
            // The file-backed fixture has no memory descriptors.
            let _ = descriptor;
            false
        }
        #[cfg(not(native_nvstore_host))]
        {
            // SAFETY: The caller validated the descriptor before taking the lock.
            unsafe {
                sys::write_descriptor(descriptor, 0, image.data, bytes.into()) == u64::from(bytes)
            }
        }
    }
}

impl Buffer<'_> {
    pub(super) fn read(&mut self, page: u32) -> bool {
        let count = self.len / PAGE_SIZE as usize;
        // SAFETY: The allocation owns count complete pages. A failed or
        // incomplete transfer is never presented to the checksum reader.
        let (lba, blocks) = self.io.location(page, count as u32);
        self.read_blocks(&self.io.disk, lba, blocks)
    }

    pub(super) fn read_blocks(&mut self, disk: &Attachment, lba: u64, blocks: u32) -> bool {
        if u64::from(blocks) * u64::from(disk.reference.block_size) != self.len as u64 {
            return false;
        }
        // SAFETY: The buffer owns exactly the requested number of sectors.
        // No bytes are exposed until the provider confirms complete success.
        unsafe { disk.read(lba, blocks, self.data.as_ptr()) }
    }

    pub(super) unsafe fn fill(&mut self, src: *const u8, descriptor: Descriptor) -> bool {
        if !src.is_null() {
            // SAFETY: The caller lends len initialized bytes disjoint from the new image.
            unsafe { copy(self.data.as_ptr(), src, self.len) };
            return true;
        }
        #[cfg(native_nvstore_host)]
        {
            let _ = descriptor;
            false
        }
        #[cfg(not(native_nvstore_host))]
        {
            // SAFETY: The caller verified descriptor length before acquiring the lock.
            unsafe {
                sys::read_descriptor(descriptor, 0, self.data.as_ptr(), self.len as u64)
                    == self.len as u64
            }
        }
    }

    pub(super) unsafe fn crc(&self) -> u32 {
        // SAFETY: Only successful complete reads and source copies reach this method.
        let data = unsafe { core::slice::from_raw_parts(self.data.as_ptr(), self.len) };
        crate::crc32::crc32(data)
    }

    pub(super) fn blocks(&mut self, disk: &Attachment, lba: u64, count: u32) -> Option<&mut [u8]> {
        if !self.read_blocks(disk, lba, count) {
            return None;
        }
        // SAFETY: The complete read initialized the exclusive allocation.
        Some(unsafe { core::slice::from_raw_parts_mut(self.data.as_ptr(), self.len) })
    }

    pub(super) fn ptr(&self) -> *mut u8 {
        self.data.as_ptr()
    }

    pub(super) fn retain(self) {
        core::mem::forget(self);
    }

    pub(super) fn pages(&mut self) -> Option<&[MetaPage; 2]> {
        if self.len != size_of::<[MetaPage; 2]>() || !(self.read(0) || self.read(0)) {
            return None;
        }
        // SAFETY: IOMallocData is word-aligned. Both pages are fully initialized
        // integers and byte arrays, with no invalid bit patterns.
        Some(unsafe { self.data.cast::<[MetaPage; 2]>().as_ref() })
    }

    pub(super) fn metadata(&mut self, marker: &[u8; 16]) -> Option<&mut MetaPage> {
        if self.len != size_of::<MetaPage>() {
            return None;
        }
        // SAFETY: The exclusive allocation is aligned, fully zeroed here and
        // retains the opaque board marker before journal fields are populated.
        unsafe {
            zero(self.data.as_ptr(), self.len);
            let page = self.data.cast::<MetaPage>().as_mut();
            crate::identity::copy_field(&mut page.key_check, marker);
            Some(page)
        }
    }

    pub(super) fn write_metadata(&self, target: u32) -> bool {
        // SAFETY: Called after metadata construction on one initialized page.
        unsafe { self.io.write_sync(target, 1, self.data.as_ptr()) }
    }
}

impl Drop for Buffer<'_> {
    fn drop(&mut self) {
        // SAFETY: Only untransferred temporary allocations reach Drop.
        unsafe { self.io.free(self.data.as_ptr(), self.len) };
    }
}
