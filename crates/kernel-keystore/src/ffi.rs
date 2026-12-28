//! Synchronous borrows for native/nvstore.hpp. No buffer survives a call.
#![allow(
    unsafe_code,
    reason = "C entry points, borrowed disk and image buffers and the kernel panic trap"
)]

use core::ffi::c_char;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::{ptr, slice};

use crate::crc32::{crc32, crc32_update};
use crate::gpt::{self, Table};
use crate::journal::{self, Fields, MetaEntry, MetaPage};

// Only the five scalar fields enter the journal. Never dereference the image data here.
#[repr(C)]
pub struct Image {
    fields: Fields,
    data: *const u8,
}

const _: () = {
    assert!(size_of::<Table>() == 40 && align_of::<Table>() == 8);
    assert!(offset_of!(Table, lba) == 0 && offset_of!(Table, usable_first) == 8);
    assert!(offset_of!(Table, usable_last) == 16 && offset_of!(Table, blocks) == 24);
    assert!(offset_of!(Table, bytes) == 28 && offset_of!(Table, entry_size) == 32);
    assert!(offset_of!(Table, crc) == 36);

    assert!(size_of::<Fields>() == 20 && align_of::<Fields>() == 4);
    assert!(offset_of!(Fields, key) == 0 && offset_of!(Fields, slot) == 4);
    assert!(offset_of!(Fields, length) == 8 && offset_of!(Fields, update_count) == 12);
    assert!(offset_of!(Fields, data_crc) == 16);
    assert!(size_of::<Image>() == 32 && align_of::<Image>() == 8);
    assert!(offset_of!(Image, fields) == 0 && offset_of!(Image, data) == 24);
    assert!(size_of::<MetaEntry>() == 32 && align_of::<MetaEntry>() == 4);
    assert!(offset_of!(MetaEntry, fields) == 0 && offset_of!(MetaEntry, reserved) == 20);

    assert!(size_of::<MetaPage>() == 4096 && align_of::<MetaPage>() == 8);
    assert!(offset_of!(MetaPage, magic) == 0 && offset_of!(MetaPage, version) == 8);
    assert!(offset_of!(MetaPage, page_size) == 12 && offset_of!(MetaPage, generation) == 16);
    assert!(offset_of!(MetaPage, slot_pages) == 24 && offset_of!(MetaPage, slot_count) == 28);
    assert!(offset_of!(MetaPage, image_count) == 32 && offset_of!(MetaPage, flags) == 36);
    assert!(offset_of!(MetaPage, key_check) == 40 && offset_of!(MetaPage, reserved0) == 56);
    assert!(offset_of!(MetaPage, entries) == 72 && offset_of!(MetaPage, reserved1) == 328);
    assert!(offset_of!(MetaPage, crc) == 4092);
};

/// # Safety
/// For nonzero len, lend that many initialized bytes in a single immutable allocation
/// of at most isize::MAX bytes for this call.
// SAFETY: nvstore_ean.cpp supplies the image buffer after a complete read or copy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_crc32(crc: u32, bytes: *const u8, len: usize) -> u32 {
    if len == 0 {
        return crc;
    }
    // SAFETY: The native image is held for this call and the byte alignment is one.
    crc32_update(crc, unsafe { slice::from_raw_parts(bytes, len) })
}

// SAFETY: The two disk dimensions are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_keystore_geometry(block_size: u32, total_blocks: u64) -> bool {
    gpt::geometry(block_size, total_blocks)
}

/// # Safety
/// Lend a fully read, exclusively owned block of block_size bytes and a distinct
/// aligned, writable table for this call.
// SAFETY: find_store_partition passes its private header allocation and local table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_gpt_header(
    block: *mut u8,
    block_size: u32,
    total_blocks: u64,
    table: &mut MaybeUninit<Table>,
) -> bool {
    // SAFETY: The native caller read exactly one block into this allocation. A u32
    // length fits in isize on both 64-bit targets and the buffer is byte-aligned.
    let block = unsafe { slice::from_raw_parts_mut(block, block_size as usize) };
    let Some(header) = gpt::header(block, total_blocks) else {
        return false;
    };
    table.write(header);
    true
}

/// # Safety
/// Lend the initialized table returned by gpt_header, the full table read into
/// one allocation, and the root UUID immutably. The two initialized LBA outputs
/// must be aligned and exclusively borrowed, disjoint from each other and the inputs.
// SAFETY: find_store_partition passes the completed table read and probe_thread's
// separate locals. Returned diagnostic strings have static lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_gpt_partition(
    table: &Table,
    entries: *const u8,
    block_size: u32,
    root_uuid: &[u8; 16],
    first: &mut u64,
    last: &mut u64,
) -> *const c_char {
    // SAFETY: header bounded the table to 1 MiB, rounded up to whole disk blocks
    // for the read. Borrow only its initialized, unpadded prefix.
    let entries = unsafe { slice::from_raw_parts(entries, table.bytes as usize) };
    match gpt::find_store_partition(table, entries, block_size, root_uuid, first, last) {
        Ok(()) => ptr::null(),
        Err(reason) => reason.as_ptr(),
    }
}

fn checksum(page: &MetaPage) -> u32 {
    // SAFETY: The checked layout contains only initialized integer and byte fields,
    // with explicit reserved bytes and no padding. Borrow through the final CRC offset.
    let bytes = unsafe {
        slice::from_raw_parts(ptr::from_ref(page).cast::<u8>(), offset_of!(MetaPage, crc))
    };
    crc32(bytes)
}

/// # Safety
/// Lend a zeroed, aligned page with the native key_check set, exclusively for
/// this call. Lend eight magic bytes and count initialized, aligned Images from
/// one ImageSet without mutation or overlap with the page.
// SAFETY: commit_locked holds the store lock and supplies a separate page allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_build_meta(
    page: &mut MetaPage,
    magic: &[u8; 8],
    generation: u64,
    images: *const Image,
    count: u32,
) {
    // SAFETY: ImageSet owns an inline array even when empty. The native caller
    // maintains count <= MAX_IMAGES on load and before every append.
    let images = unsafe { slice::from_raw_parts(images, count as usize) };
    journal::build_meta(
        page,
        magic,
        generation,
        images.iter().map(|im| im.fields),
        checksum,
    );
}

/// # Safety
/// Lend a fully initialized, aligned page and eight magic bytes immutably for the call.
// SAFETY: open_store_locked checks each complete page only after a successful read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_meta_valid(page: &MetaPage, magic: &[u8; 8]) -> bool {
    journal::meta_valid(page, magic, checksum)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. The driver link
    // rejects any reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
