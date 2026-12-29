//! SD snapshot scan and recorded partition match from partition_map.hpp and boot_device.cpp.
#![forbid(unsafe_code)]

pub mod card;
#[cfg(test)]
mod tests;

pub const SECTOR: usize = 512;
// APFS type 7C3457EF-0000-11AA-AA11-00306543ECAC, in GPT byte order.
const APFS: [u8; 16] = [
    0xef, 0x57, 0x34, 0x7c, 0x00, 0x00, 0xaa, 0x11, 0xaa, 0x11, 0x00, 0x30, 0x65, 0x43, 0xec, 0xac,
];

struct Table {
    pub start: u64,
    pub count: u32,
    pub width: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Partitions {
    pub has_apfs: bool,
    pub has_root: bool,
}

fn read32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(offset..)?.first_chunk()?))
}

fn read64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*bytes.get(offset..)?.first_chunk()?))
}

fn table(header: &[u8]) -> Option<Table> {
    if header.first_chunk()? != b"EFI PART" {
        return None;
    }
    let start = read64(header, 72)?;
    let width = read32(header, 84)?;
    if start < 2 || !(128..=512).contains(&width) || !width.is_multiple_of(8) {
        return None;
    }
    Some(Table {
        start,
        count: read32(header, 80)?,
        width,
    })
}

pub fn root_entry(entry: &[u8; 32], uuid: &[u8; 16]) -> bool {
    entry.starts_with(&APFS) && entry.ends_with(uuid)
}

/// Scan only complete, potentially unaligned entries in the supplied sectors.
/// The on-disk table can extend past the snapshot or straddle sector boundaries.
pub fn prefix(disk: &[u8], recorded: Option<&[u8; 16]>) -> Partitions {
    let mut result = Partitions::default();
    let Some(header) = disk.get(SECTOR..2 * SECTOR) else {
        return result;
    };
    let Some(table) = table(header) else {
        return result;
    };
    if table.start >= (disk.len() / SECTOR) as u64 {
        return result;
    }
    let Some(entries) = disk.get(table.start as usize * SECTOR..) else {
        return result;
    };
    for entry in entries
        .chunks_exact(table.width as usize)
        .take(table.count as usize)
    {
        if !entry.starts_with(&APFS) {
            continue;
        }
        let first = read64(entry, 32).unwrap_or(0);
        if first == 0 || read64(entry, 40).unwrap_or(0) < first {
            continue;
        }
        result.has_apfs = true;
        if let Some(uuid) = recorded
            && let Some(fields) = entry.first_chunk()
            && root_entry(fields, uuid)
        {
            result.has_root = true;
            break;
        }
    }
    result
}
