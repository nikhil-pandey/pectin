//! The little-endian PECTNV01 metadata page. The store owns both copies and the image data.
#![forbid(unsafe_code)]

#[cfg(not(target_endian = "little"))]
compile_error!("The native EAN journal requires little-endian storage");

pub const PAGE_SIZE: u32 = 4096;
const SLOT_PAGES: u32 = 36;
const SLOT_COUNT: u32 = 6;
pub const MIN_PART_PAGES: u64 = (2 + SLOT_PAGES * SLOT_COUNT) as u64;
pub const MAX_IMAGES: usize = 8;
const VERSION: u32 = 1;

// The five words common to an in-memory Image and a journal entry.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fields {
    pub key: u32,
    pub slot: u32,
    pub length: u32,
    pub update_count: u32,
    pub data_crc: u32,
}

#[repr(C)]
pub struct MetaEntry {
    pub fields: Fields,
    pub reserved: [u32; 3],
}

#[repr(C)]
pub struct MetaPage {
    pub magic: [u8; 8],
    pub version: u32,
    pub page_size: u32,
    pub generation: u64,
    pub slot_pages: u32,
    pub slot_count: u32,
    pub image_count: u32,
    pub flags: u32,
    pub key_check: [u8; 16],
    pub reserved0: [u8; 16],
    pub entries: [MetaEntry; MAX_IMAGES],
    pub reserved1: [u8; PAGE_SIZE as usize - 72 - 32 * MAX_IMAGES - 4],
    pub crc: u32,
}

/// Native code zeroes the allocation and places the board's opaque marker in key_check.
pub fn build_meta(
    page: &mut MetaPage,
    magic: &[u8; 8],
    generation: u64,
    images: impl ExactSizeIterator<Item = Fields>,
    checksum: impl FnOnce(&MetaPage) -> u32,
) {
    page.magic = *magic;
    page.version = VERSION;
    page.page_size = PAGE_SIZE;
    page.generation = generation;
    page.slot_pages = SLOT_PAGES;
    page.slot_count = SLOT_COUNT;
    page.image_count = images.len() as u32;
    for (entry, fields) in page.entries.iter_mut().zip(images) {
        entry.fields = fields;
    }
    page.crc = checksum(page);
}

pub fn meta_valid(
    page: &MetaPage,
    magic: &[u8; 8],
    checksum: impl FnOnce(&MetaPage) -> u32,
) -> bool {
    if page.magic != *magic
        || page.version != VERSION
        || page.page_size != PAGE_SIZE
        || page.slot_pages != SLOT_PAGES
        || page.slot_count != SLOT_COUNT
        || page.image_count as usize > MAX_IMAGES
        || page.generation == 0
        || checksum(page) != page.crc
    {
        return false;
    }
    let mut slots = 0u32;
    for (index, entry) in page
        .entries
        .iter()
        .take(page.image_count as usize)
        .enumerate()
    {
        let fields = &entry.fields;
        if fields.slot >= SLOT_COUNT
            || slots & (1 << fields.slot) != 0
            || fields.length == 0
            || fields.length > SLOT_PAGES * PAGE_SIZE
            || !fields.length.is_multiple_of(PAGE_SIZE)
        {
            return false;
        }
        slots |= 1 << fields.slot;
        if page
            .entries
            .iter()
            .take(index)
            .any(|prev| prev.fields.key == fields.key)
        {
            return false;
        }
    }
    true
}
