//! Apple-managed USB block storage from drivers/storage/apple_block_raw.cpp
//! at 685a80a8. Use synchronous IOStorage calls below the whole-disk IOMedia.
#![allow(
    unsafe_code,
    reason = "XNU object lifetimes and synchronous descriptor transfers"
)]

use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_driver_block::block;

const INDEX: u32 = 0x4142_4c4b; // ABLK
const CHUNK: usize = 256 * 1024;
const INPUT: u32 = 1;
const OUTPUT: u32 = 2;
type Object = *mut c_void;
type Bytes = *mut MaybeUninit<u8>;

// SAFETY: kernel/runtime/darwin_abi.hpp supplies these signatures. The driver
// build checks all imports before resolving the target's addresses.
unsafe extern "C" {
    static kpi_gIOServicePlane: *const c_void;
    fn kpi_IORegistryEntry_copyParentEntry(entry: *const c_void, plane: *const c_void) -> Object;
    fn kpi_IORegistryEntry_copyProperty(entry: *const c_void, name: *const c_char) -> Object;
    fn kpi_OSMetaClassBase_metaCast(entry: *const c_void, name: *const c_char) -> Object;
    fn kpi_OSNumber_unsigned64BitValue(number: *const c_void) -> u64;
    fn kpi_OSObject_retain(object: *const c_void);
    fn kpi_OSObject_release(object: *const c_void);
    fn kpi_IOService_isInactive(service: *const c_void) -> bool;
    fn kpi_IOBufferMemoryDescriptor_withOptions(
        direction: u32,
        capacity: usize,
        alignment: usize,
    ) -> Object;
    fn kpi_IOBufferMemoryDescriptor_getBytesNoCopy(descriptor: Object) -> Bytes;
    fn kpi_IOGeneralMemoryDescriptor_prepare(descriptor: Object, direction: u32) -> i32;
    fn kpi_IOGeneralMemoryDescriptor_complete(descriptor: Object, direction: u32) -> i32;
    fn kpi_IOStorage_read(
        driver: Object,
        client: Object,
        offset: u64,
        descriptor: Object,
        attributes: Object,
        actual: &mut u64,
    ) -> i32;
    fn kpi_IOStorage_write(
        driver: Object,
        client: Object,
        offset: u64,
        descriptor: Object,
        attributes: Object,
        actual: &mut u64,
    ) -> i32;
    fn kpi_IOBlockStorageDriver_synchronize(
        driver: Object,
        client: Object,
        start: u64,
        bytes: u64,
        options: u32,
    ) -> i32;
}

#[repr(C)]
pub(crate) struct RawDiskRef {
    index: u32,
    generation: u32,
    block_size: u32,
    total_blocks: u64,
    vendor: u16,
    product: u16,
}

const _: () = {
    assert!(size_of::<RawDiskRef>() == 32 && align_of::<RawDiskRef>() == 8);
    assert!(offset_of!(RawDiskRef, index) == 0 && offset_of!(RawDiskRef, generation) == 4);
    assert!(offset_of!(RawDiskRef, block_size) == 8 && offset_of!(RawDiskRef, total_blocks) == 16);
    assert!(offset_of!(RawDiskRef, vendor) == 24 && offset_of!(RawDiskRef, product) == 26);
};

struct Disk {
    driver: Object,
    generation: u32,
    block_size: u32,
    total_blocks: u64,
}

// The sole startup probe resolves and reads the disk before publication.
// All subsequent transactions run under the store lock in nvstore_ean.cpp.
static mut DISK: Disk = Disk {
    driver: ptr::null_mut(),
    generation: 0,
    block_size: 0,
    total_blocks: 0,
};

struct Retained(Object);

impl Drop for Retained {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Each non-null object came from a copying registry
            // accessor, a descriptor factory or the previous driver retain.
            unsafe { kpi_OSObject_release(self.0) };
        }
    }
}

unsafe fn number(entry: *const c_void, name: &'static CStr) -> Option<u64> {
    // SAFETY: The caller holds the entry. Retain the property until the
    // checked OSNumber conversion and value read have finished.
    unsafe {
        let property = Retained(kpi_IORegistryEntry_copyProperty(entry, name.as_ptr()));
        if property.0.is_null() {
            return None;
        }
        let value = kpi_OSMetaClassBase_metaCast(property.0, c"OSNumber".as_ptr());
        (!value.is_null()).then(|| kpi_OSNumber_unsigned64BitValue(value))
    }
}

unsafe fn usb_identity(driver: Object) -> Option<(u16, u16)> {
    let mut entry = driver;
    let mut held = Retained(ptr::null_mut());
    for _ in 0..16 {
        // SAFETY: The first entry belongs to the probe. Copy the next
        // parent before dropping the previous one and stop at the first
        // USB host device, even if its identity properties are missing.
        unsafe {
            let parent = kpi_IORegistryEntry_copyParentEntry(entry, kpi_gIOServicePlane);
            drop(held);
            held = Retained(parent);
            entry = held.0;
            if entry.is_null() {
                return None;
            }
            if !kpi_OSMetaClassBase_metaCast(entry, c"IOUSBHostDevice".as_ptr()).is_null() {
                let vendor = number(entry, c"idVendor")?;
                let product = number(entry, c"idProduct")?;
                return Some((vendor as u16, product as u16));
            }
        }
    }
    None
}

/// # Safety
/// Run under exclusive startup-probe ownership. Keep both registry entries
/// live if non-null and lend a disjoint initialized disk reference.
// SAFETY: resolve_root_disk retains the driver and whole-disk media for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_usb_open(
    driver: Object,
    whole: *const c_void,
    out: &mut RawDiskRef,
) -> bool {
    if driver.is_null() || whole.is_null() {
        return false;
    }
    // SAFETY: The provider chain has been retained and both entries remain
    // live through all synchronous class and geometry queries.
    let (vendor, product, block_size, bytes) = unsafe {
        if kpi_OSMetaClassBase_metaCast(driver, c"IOBlockStorageDriver".as_ptr()).is_null() {
            return false;
        }
        let Some((vendor, product)) = usb_identity(driver) else {
            return false;
        };
        let Some(block_size) = number(whole, c"Preferred Block Size") else {
            return false;
        };
        let Some(bytes) = number(whole, c"Size") else {
            return false;
        };
        (vendor, product, block_size, bytes)
    };
    let blocks = block::raw_blocks(bytes, block_size);
    if blocks == 0 {
        return false;
    }
    // SAFETY: The probe is the sole writer. Retain first in case the new
    // driver is identical to the old one. No transfer can observe a change.
    let generation = unsafe {
        kpi_OSObject_retain(driver);
        drop(Retained(DISK.driver));
        let generation = DISK.generation.wrapping_add(1);
        DISK = Disk {
            driver,
            generation,
            block_size: block_size as u32,
            total_blocks: blocks,
        };
        generation
    };
    out.index = INDEX;
    out.generation = generation;
    out.block_size = block_size as u32;
    out.total_blocks = blocks;
    out.vendor = vendor;
    out.product = product;
    true
}

unsafe fn live(reference: &RawDiskRef) -> Option<&Disk> {
    // SAFETY: Only the installing probe or a serialized transfer can
    // borrow the disk. The driver is retained across inactive checks.
    unsafe {
        let slot = &raw const DISK;
        let disk = &*slot;
        (reference.index == INDEX
            && !disk.driver.is_null()
            && reference.generation == disk.generation
            && !kpi_IOService_isInactive(disk.driver))
        .then_some(disk)
    }
}

// Copy object representations, including padding. Keep the byte loop local
// so a freestanding transfer need not call the toolchain's memcpy.
unsafe fn copy(source: *const MaybeUninit<u8>, destination: Bytes, bytes: usize) {
    for i in 0..bytes {
        // SAFETY: Both ranges cover this chunk and are disjoint. A byte
        // representation may contain uninitialized padding in either buffer.
        unsafe { destination.add(i).write(source.add(i).read()) };
    }
}

unsafe fn transfer(
    reference: &RawDiskRef,
    lba: u64,
    blocks: u32,
    buffer: Bytes,
    direction: u32,
) -> bool {
    if buffer.is_null() || blocks == 0 {
        return false;
    }
    // SAFETY: The probe or store lock excludes replacement for the full call.
    let Some(disk) = (unsafe { live(reference) }) else {
        return false;
    };
    if !block::raw_range(lba, blocks, disk.total_blocks) {
        return false;
    }
    let size = disk.block_size as usize;
    let total = blocks as usize * size;
    let mut done = 0;
    while done < total {
        let bytes = (total - done).min(CHUNK);
        // SAFETY: The active disk has 512- or 4096-byte blocks. The checked
        // range fits its media. A fresh 4096-aligned descriptor owns this
        // chunk through completion. Both IOStorage methods are synchronous.
        unsafe {
            let descriptor = Retained(kpi_IOBufferMemoryDescriptor_withOptions(
                direction, bytes, 4096,
            ));
            let md = descriptor.0;
            if md.is_null() {
                return false;
            }
            let mapped = kpi_IOBufferMemoryDescriptor_getBytesNoCopy(md);
            if mapped.is_null() || kpi_IOGeneralMemoryDescriptor_prepare(md, direction) != 0 {
                return false;
            }
            let mut actual = 0;
            let offset = lba * size as u64 + done as u64;
            let driver = disk.driver;
            let status = if direction == INPUT {
                kpi_IOStorage_read(driver, driver, offset, md, ptr::null_mut(), &mut actual)
            } else {
                copy(buffer.add(done), mapped, bytes);
                kpi_IOStorage_write(driver, driver, offset, md, ptr::null_mut(), &mut actual)
            };
            let ok = status == 0 && actual == bytes as u64;
            if ok && direction == INPUT {
                copy(mapped, buffer.add(done), bytes);
            }
            kpi_IOGeneralMemoryDescriptor_complete(md, direction);
            if !ok {
                return false;
            }
        }
        done += bytes;
    }
    true
}

/// # Safety
/// Hold the probe or store lock and lend a separate writable buffer for
/// the requested blocks if non-null. Keep the disk reference live.
// SAFETY: The native reader supplies the checked page buffer and block count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_usb_read(
    reference: &RawDiskRef,
    lba: u64,
    blocks: u32,
    out: Object,
) -> bool {
    // SAFETY: The caller supplies exclusive writable storage for the transfer.
    unsafe { transfer(reference, lba, blocks, out.cast(), INPUT) }
}

/// # Safety
/// Hold the probe or store lock and retain the readable source bytes for
/// the requested blocks if non-null. Keep the disk reference live.
// SAFETY: The native writer retains the source throughout synchronous I/O.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_usb_write(
    reference: &RawDiskRef,
    lba: u64,
    blocks: u32,
    input: *const c_void,
) -> bool {
    // SAFETY: OUTPUT copies from the immutable source only.
    unsafe { transfer(reference, lba, blocks, input.cast_mut().cast(), OUTPUT) }
}

/// # Safety
/// Hold the probe or store lock and lend the live reference through return.
// SAFETY: The caller serializes cache synchronization with the other operations.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_usb_sync(reference: &RawDiskRef) -> bool {
    // SAFETY: A matching active disk retains its driver for the full operation.
    unsafe {
        live(reference).is_some_and(|disk| {
            kpi_IOBlockStorageDriver_synchronize(disk.driver, disk.driver, 0, 0, 0) == 0
        })
    }
}
