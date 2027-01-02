//! Primary GPT validation and startup partition selection from nvstore_ean.cpp.
#![forbid(unsafe_code)]

use crate::crc32::crc32;
use crate::journal::{MIN_PART_PAGES, PAGE_SIZE};
use core::ffi::CStr;

// GPT type GUIDs in on-disk byte order.
const STORE: [u8; 16] = [
    0x7a, 0xbb, 0x9a, 0xf8, 0xae, 0x0f, 0xdf, 0x4f, 0x8b, 0xe8, 0x25, 0x94, 0x37, 0x63, 0xb0, 0x1b,
];
const APFS: [u8; 16] = [
    0xef, 0x57, 0x34, 0x7c, 0x00, 0x00, 0xaa, 0x11, 0xaa, 0x11, 0x00, 0x30, 0x65, 0x43, 0xec, 0xac,
];

pub const INVALID: &CStr = c"startup disk GPT is unreadable or invalid";

pub fn geometry(block_size: u32, total_blocks: u64) -> bool {
    matches!(block_size, 512 | PAGE_SIZE) && total_blocks >= 3
}

/// Native code reads whole blocks. Only the declared table bytes enter the CRC and scan.
#[repr(C)]
pub struct Table {
    pub lba: u64,
    pub usable_first: u64,
    pub usable_last: u64,
    pub blocks: u32,
    pub bytes: u32,
    pub entry_size: u32,
    pub crc: u32,
}

fn read32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(offset..)?.first_chunk()?))
}

fn read64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*bytes.get(offset..)?.first_chunk()?))
}

// Construct the table in the caller to avoid the freestanding memcpy that uses x18.
#[inline(always)]
pub fn header(block: &mut [u8], total_blocks: u64) -> Option<Table> {
    let block_size = u32::try_from(block.len()).ok()?;
    if !geometry(block_size, total_blocks) || read64(block, 0)? != u64::from_le_bytes(*b"EFI PART")
    {
        return None;
    }
    let size = read32(block, 12)?;
    if !(92..=block_size).contains(&size) {
        return None;
    }
    let crc = read32(block, 16)?;
    block.get_mut(16..20)?.fill(0);
    if crc32(block.get(..size as usize)?) != crc || read64(block, 24)? != 1 {
        return None;
    }
    let usable_first = read64(block, 40)?;
    let usable_last = read64(block, 48)?;
    let lba = read64(block, 72)?;
    let count = read32(block, 80)?;
    let entry_size = read32(block, 84)?;
    if !(1..=1024).contains(&count)
        || !(128..=1024).contains(&entry_size)
        || !entry_size.is_multiple_of(8)
    {
        return None;
    }
    let bytes = count * entry_size;
    let blocks = bytes.div_ceil(block_size);
    if usable_last < usable_first
        || usable_last >= total_blocks - 1
        || lba < 2
        || lba >= usable_first
        || u64::from(blocks) > usable_first - lba
    {
        return None;
    }
    Some(Table {
        lba,
        usable_first,
        usable_last,
        blocks,
        bytes,
        entry_size,
        crc: read32(block, 88)?,
    })
}

struct Entry<'a> {
    kind: &'a [u8; 16],
    uuid: &'a [u8; 16],
    first: u64,
    last: u64,
}

fn entry(bytes: &[u8]) -> Option<Entry<'_>> {
    Some(Entry {
        kind: bytes.first_chunk()?,
        uuid: bytes.get(16..)?.first_chunk()?,
        first: read64(bytes, 32)?,
        last: read64(bytes, 40)?,
    })
}

pub fn find_store_partition(
    table: &Table,
    entries: &[u8],
    block_size: u32,
    root_uuid: &[u8; 16],
    nv_first: &mut u64,
    nv_last: &mut u64,
) -> Result<(), &'static CStr> {
    if table.entry_size < 128 || crc32(entries) != table.crc {
        return Err(INVALID);
    }
    let entries = entries.chunks_exact(table.entry_size as usize);
    let mut root = false;
    let mut store = None;
    for (index, bytes) in entries.clone().enumerate() {
        let e = entry(bytes).ok_or(INVALID)?;
        if *e.kind == [0; 16] {
            continue;
        }
        if e.first < table.usable_first || e.last < e.first || e.last > table.usable_last {
            return Err(c"startup GPT contains an invalid partition extent");
        }
        if e.uuid == root_uuid {
            if root || *e.kind != APFS {
                return Err(c"startup media UUID does not identify a unique APFS GPT entry");
            }
            root = true;
        }
        if *e.kind == STORE {
            if store.is_some() || *e.uuid == [0; 16] {
                return Err(c"startup GPT does not contain a unique valid keystore partition");
            }
            store = Some((index, e.uuid));
            *nv_first = e.first;
            *nv_last = e.last;
        }
    }
    if !root {
        return Err(c"startup media UUID is missing from its GPT");
    }
    let (store_index, store_uuid) = store.ok_or(c"startup disk has no keystore partition")?;
    let blocks_per_page = match block_size {
        512 => u64::from(PAGE_SIZE / 512),
        PAGE_SIZE => 1,
        _ => return Err(INVALID),
    };
    if !nv_first.is_multiple_of(blocks_per_page)
        || (*nv_last - *nv_first + 1) / blocks_per_page < MIN_PART_PAGES
    {
        return Err(c"keystore partition is misaligned or too small");
    }
    for (index, bytes) in entries.enumerate() {
        let e = entry(bytes).ok_or(INVALID)?;
        if index == store_index || *e.kind == [0; 16] {
            continue;
        }
        if e.uuid == store_uuid || (e.first <= *nv_last && e.last >= *nv_first) {
            return Err(c"keystore GPT entry overlaps another partition or shares its UUID");
        }
    }
    Ok(())
}
