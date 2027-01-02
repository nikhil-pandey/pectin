//! CYW43455 boot handoff from drivers/wifi/{wifi_cyw43455,cyw43455_firmware}.cpp at ff98ba3d.
//! Registry objects and mappings follow the same lifetime rules as the Bluetooth handoff.
#![allow(
    unsafe_code,
    reason = "Borrowed 26B131 registry properties, mapped boot data and C linkage"
)]

use crate::ffi::{copied_board_mac, decode_descriptor};
use crate::firmware::{self, Descriptor};
use crate::station_ffi::ByteView;
use core::ffi::{CStr, c_char, c_void};
use core::mem::MaybeUninit;
use pectin_kernel_iokit::{Mapping, log_words};
use pectin_platform_firmware::radio;

type Object = *mut c_void;

// SAFETY: These declarations match kernel/runtime/darwin_abi.hpp on 26B131.
unsafe extern "C" {
    pub(super) fn kpi_IOBSDRegistryEntryForDeviceTree(path: *const c_char) -> Object;
    fn kpi_IORegistryEntry_copyProperty(entry: Object, name: *const c_char) -> Object;
    pub(super) fn kpi_OSMetaClassBase_metaCast(object: Object, name: *const c_char) -> Object;
    fn kpi_OSData_getLength(data: Object) -> u32;
    fn kpi_OSData_getBytesNoCopy(data: Object) -> *const u8;
    pub(super) fn kpi_OSObject_release(object: *const c_void);
    fn kpi_ml_io_map(physical: u64, bytes: u64) -> usize;
    fn kpi_IOMallocData(bytes: usize) -> *mut MaybeUninit<u8>;
    fn kpi_IOFreeData(address: *mut MaybeUninit<u8>, bytes: usize);
}

fn chosen<T>(name: &CStr, decode: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    // SAFETY: The property retains its storage independently of the entry.
    // Borrow its bytes only after the OSData check. The decoder cannot return
    // a reference to them and both retained objects are released once.
    unsafe {
        let entry = kpi_IOBSDRegistryEntryForDeviceTree(c"/chosen".as_ptr());
        if entry.is_null() {
            return None;
        }
        let property = kpi_IORegistryEntry_copyProperty(entry, name.as_ptr());
        kpi_OSObject_release(entry);
        if property.is_null() {
            return None;
        }
        let result = if kpi_OSMetaClassBase_metaCast(property, c"OSData".as_ptr()).is_null() {
            None
        } else {
            let bytes = kpi_OSData_getBytesNoCopy(property);
            let length = kpi_OSData_getLength(property);
            ByteView::new(bytes, length as usize)
                .as_slice()
                .and_then(decode)
        };
        kpi_OSObject_release(property);
        result
    }
}

/// # Safety
/// Exclusively lend the probe's initialized mapping and separate writable
/// descriptor. The boot reservation must remain readable, including padding.
// SAFETY: The single probe thread hands the mapping to upload only on success.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_map_firmware(
    image: &mut Mapping,
    out: &mut MaybeUninit<Descriptor>,
) -> bool {
    let decoded = chosen(c"pi5-wifi-firmware", |bytes| {
        decode_descriptor(Some(bytes), out).then_some(())
    });
    if decoded.is_none() {
        return false;
    }
    // SAFETY: The decoder published the five fields before returning success.
    let d = unsafe { out.assume_init_ref() };
    if !image.map(
        firmware::ADDRESS.into(),
        d.bytes as usize,
        |start, length| {
            // SAFETY: The descriptor fits in the unmanaged Wi-Fi reservation.
            unsafe { kpi_ml_io_map(start, length) }
        },
    ) {
        return false;
    }
    // SAFETY: Stage 1 cleans the region to PoC. The covering pages include
    // the padded last word, but only the descriptor's bytes enter the CRC.
    let crc = radio::firmware_crc32(|off| unsafe { image.read32(off as usize) }, d.bytes);
    if crc != d.crc32 {
        // SAFETY: The two words match the two unsigned hex conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] firmware checksum mismatch (got=%08x expected=%08x)\n",
                &[crc.into(), d.crc32.into()],
            )
        };
        return false;
    }
    // SAFETY: The four unsigned words follow the format in the original probe.
    unsafe {
        log_words(
            c"[pectin:wifi] firmware handoff verified (bin=%u nvram=%u clm=%u crc32=%08x)\n",
            &[
                d.binary_bytes.into(),
                d.nvram_bytes.into(),
                d.clm_bytes.into(),
                crc.into(),
            ],
        )
    };
    true
}

/// # Safety
/// Retain a mapping covering all aligned words touched by the requested
/// byte range. Lend a disjoint writable output for the whole copy.
unsafe fn copy(image: &Mapping, offset: u32, dest: *mut MaybeUninit<u8>, size: u32) {
    if size == 0 {
        return;
    }
    // SAFETY: A u32 length fits isize on this target. The allocation can
    // be uninitialized. Never form a byte slice over the device mapping.
    let output = unsafe { core::slice::from_raw_parts_mut(dest, size as usize) };
    // SAFETY: The reader requests only aligned words intersecting the range.
    radio::copy_bytes(|off| unsafe { image.read32(off as usize) }, offset, output);
}

/// # Safety
/// Supply a live firmware mapping and a range inside the verified image.
/// Exclusively lend a separate output allocation for size bytes.
// SAFETY: The upload and CLM loops retain the image and their private scratch buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_radio_copy_bytes(
    image: &Mapping,
    offset: u32,
    dest: *mut MaybeUninit<u8>,
    size: u32,
) {
    // SAFETY: The mapping covers the selected words including any tail padding.
    unsafe { copy(image, offset, dest, size) };
}

/// # Safety
/// Exclusively lend the six-byte output for this synchronous call.
// SAFETY: Firmware upload owns the result until NVRAM packing completes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_read_mac(out: &mut MaybeUninit<[u8; 6]>) -> bool {
    let Some((address, size)) = chosen(c"firmware-fdt", firmware::tree_location) else {
        return false;
    };
    let mut fdt = Mapping::default();
    if !fdt.map(address, size as usize, |start, bytes| {
        // SAFETY: tree_location checks the full padded span before mapping.
        unsafe { kpi_ml_io_map(start, bytes) }
    }) {
        return false;
    }
    // SAFETY: The validated tree fits in this separate XNU allocation.
    // All bytes are copied before parsing and the address is returned by
    // value before freeing the buffer with its original size.
    let address = unsafe {
        let buffer = kpi_IOMallocData(size as usize);
        if buffer.is_null() {
            return false;
        }
        copy(&fdt, 0, buffer, size);
        let mac = copied_board_mac(ByteView::new(buffer.cast(), size as usize));
        kpi_IOFreeData(buffer, size as usize);
        mac
    };
    let Some(mac) = address else {
        return false;
    };
    out.write(mac);
    true
}
