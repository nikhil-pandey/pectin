//! Synchronous borrows for native/nvstore.hpp and native/identity.hpp.
#![allow(
    unsafe_code,
    reason = "C entry points, borrowed disk and image buffers and the kernel panic trap"
)]

use core::ffi::c_char;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::{ptr, slice};

use crate::crc32::{crc32, crc32_update};
use crate::gpt::{self, Table};
use crate::journal::{
    self, CommitPlan, ErasePlan, Fields, KeyChange, LoadAttempt, MetaEntry, MetaPage, ReadPlan,
    RecoveryPlan, SwapPlan, WritePlan,
};

pub(crate) mod identity;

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

    assert!(size_of::<LoadAttempt>() == 3 && align_of::<LoadAttempt>() == 1);
    assert!(offset_of!(LoadAttempt, copy) == 0 && offset_of!(LoadAttempt, partial) == 1);
    assert!(offset_of!(LoadAttempt, discard_newer) == 2);
    assert!(size_of::<RecoveryPlan>() == 32 && align_of::<RecoveryPlan>() == 8);
    assert!(offset_of!(RecoveryPlan, floor) == 0 && offset_of!(RecoveryPlan, slots) == 8);
    assert!(offset_of!(RecoveryPlan, attempts) == 16);
    assert!(size_of::<CommitPlan>() == 16 && align_of::<CommitPlan>() == 8);
    assert!(offset_of!(CommitPlan, generation) == 0 && offset_of!(CommitPlan, target) == 8);
    assert!(offset_of!(CommitPlan, slots) == 12);
    assert!(size_of::<WritePlan>() == 16 && align_of::<WritePlan>() == 4);
    assert!(offset_of!(WritePlan, status) == 0 && offset_of!(WritePlan, position) == 4);
    assert!(offset_of!(WritePlan, slot) == 8 && offset_of!(WritePlan, updates) == 12);
    assert!(size_of::<ReadPlan>() == 16 && align_of::<ReadPlan>() == 4);
    assert!(offset_of!(ReadPlan, status) == 0 && offset_of!(ReadPlan, position) == 4);
    assert!(offset_of!(ReadPlan, bytes) == 8 && offset_of!(ReadPlan, padding) == 12);
    assert!(size_of::<KeyChange>() == 8 && align_of::<KeyChange>() == 4);
    assert!(offset_of!(KeyChange, position) == 0 && offset_of!(KeyChange, key) == 4);
    assert!(size_of::<SwapPlan>() == 20 && align_of::<SwapPlan>() == 4);
    assert!(offset_of!(SwapPlan, status) == 0 && offset_of!(SwapPlan, changes) == 4);
    assert!(size_of::<ErasePlan>() == 12 && align_of::<ErasePlan>() == 4);
    assert!(offset_of!(ErasePlan, remove) == 0 && offset_of!(ErasePlan, position) == 4);
    assert!(offset_of!(ErasePlan, remaining) == 8);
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

pub(super) fn checksum(page: &MetaPage) -> u32 {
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

/// # Safety
/// Lend two aligned, fully read metadata pages and their two generation numbers
/// immutably for this call. Supply zero for any copy that failed validation.
// SAFETY: open_store_locked holds both allocations stable under the store lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_recovery(
    pages: &[MetaPage; 2],
    generations: &[u64; 2],
    floor: u64,
) -> RecoveryPlan {
    journal::recovery(pages, *generations, floor)
}

fn fields(images: &[Image]) -> impl ExactSizeIterator<Item = Fields> + Clone {
    images.iter().map(|image| image.fields)
}

/// # Safety
/// Lend count initialized, aligned Images from one ImageSet and both generation
/// numbers immutably for this call. All image slots must be valid.
// SAFETY: commit_locked holds the store lock and owns the proposed image set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_commit(
    images: *const Image,
    count: u32,
    generations: &[u64; 2],
    floor: u64,
) -> CommitPlan {
    // SAFETY: The caller lends the active prefix of the inline array, even when empty.
    let images = unsafe { slice::from_raw_parts(images, count as usize) };
    journal::commit(fields(images), *generations, floor)
}

/// # Safety
/// Lend count initialized, aligned Images from one ImageSet immutably for this call.
// SAFETY: find_image is called with the store lock held and the set's own count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_find_image(
    images: *const Image,
    count: u32,
    key: u32,
) -> i32 {
    // SAFETY: The caller supplies the active prefix of its inline array of at most eight images.
    let images = unsafe { slice::from_raw_parts(images, count as usize) };
    journal::find_image(fields(images), key).map_or(-1, |(index, _)| index as i32)
}

/// # Safety
/// Lend count initialized, aligned Images from one ImageSet immutably for this
/// call. All image slots must be valid.
// SAFETY: ean_write_locked holds the store lock and supplies the current set and its count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_plan_write(
    images: *const Image,
    count: u32,
    key: u32,
    length: u32,
    reserved: u32,
) -> WritePlan {
    // SAFETY: The native caller maintains at most MAX_IMAGES in the inline array.
    let images = unsafe { slice::from_raw_parts(images, count as usize) };
    journal::plan_write(fields(images), key, length, reserved)
}

/// # Safety
/// Lend count initialized, aligned Images from one ImageSet immutably for this call.
// SAFETY: ean_read_locked supplies the current set and count under the store lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_plan_read(
    images: *const Image,
    count: u32,
    key: u32,
    length: u32,
    direct_buffer: bool,
) -> ReadPlan {
    // SAFETY: The caller lends the active prefix of its inline array, even when empty.
    let images = unsafe { slice::from_raw_parts(images, count as usize) };
    journal::plan_read(fields(images), key, length, direct_buffer)
}

/// # Safety
/// Lend count initialized, aligned Images from one ImageSet immutably for this call.
// SAFETY: ean_swap_locked holds the store lock and applies changes only to a later copy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_plan_swap(
    images: *const Image,
    count: u32,
    a: u32,
    b: u32,
) -> SwapPlan {
    // SAFETY: The caller lends the active prefix of its inline array, even when empty.
    let images = unsafe { slice::from_raw_parts(images, count as usize) };
    journal::plan_swap(fields(images), a, b)
}

/// # Safety
/// Lend count initialized, aligned Images from one ImageSet immutably for this call.
// SAFETY: ean_erase_locked holds the store lock and owns the proposed image set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_keystore_plan_erase(
    images: *const Image,
    count: u32,
    key: u32,
) -> ErasePlan {
    // SAFETY: The caller lends the active prefix of its inline array, even when empty.
    let images = unsafe { slice::from_raw_parts(images, count as usize) };
    journal::plan_erase(fields(images), key)
}

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. The driver link
    // rejects any reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
