//! Block transfers and media reports from drivers/storage at fa7c578.
#![forbid(unsafe_code)]

#[repr(C)]
pub struct Chunk {
    pub lba: u64,
    pub offset: u64,
    pub blocks: u32,
    pub bytes: u64,
}

#[repr(C)]
#[derive(Default)]
pub struct Progress {
    pub bytes: u64,
    pub complete: bool,
}

/// Count a chunk only when both DMA and any copy have completed under the lock.
pub fn issue(
    mut first: u64,
    mut count: u64,
    sector: u32,
    maximum: u32,
    mut transfer: impl FnMut(Chunk) -> bool,
) -> Progress {
    let mut progress = Progress::default();
    if sector == 0 || maximum == 0 {
        return progress;
    }
    while count != 0 {
        let blocks = count.min(u64::from(maximum)) as u32;
        let bytes = u64::from(blocks) * u64::from(sector);
        if !transfer(Chunk {
            lba: first,
            offset: progress.bytes,
            blocks,
            bytes,
        }) {
            return progress;
        }
        progress.bytes = progress.bytes.wrapping_add(bytes);
        first = first.wrapping_add(u64::from(blocks));
        count -= u64::from(blocks);
    }
    progress.complete = true;
    progress
}

/// A write fills the bounce buffer before DMA. A read copies out after successful DMA.
pub fn buffered(write: bool, copy: impl FnOnce() -> bool, device: impl FnOnce() -> bool) -> bool {
    if write {
        return copy() && device();
    }
    device() && copy()
}

// Cam396's Project Malum alignment rules, via drivers/storage/request.hpp.
// https://github.com/Cam396/ProjectMalum/commit/783248d
// https://github.com/Cam396/ProjectMalum/commit/db7da2c
pub fn direct(address: u64, write: bool) -> bool {
    let mask = if write { 3 } else { 63 };
    address & mask == 0
}

#[repr(C)]
#[derive(Default)]
pub struct Measurement {
    pub value: u64,
    pub valid: bool,
}

#[repr(u8)]
pub enum Query {
    Capacity,
    Sector,
    LastBlock,
}

pub fn geometry(blocks: u64, sector: u32, attached: bool, query: Query) -> Measurement {
    if !attached {
        return Measurement::default();
    }
    let value = match query {
        Query::Capacity => blocks.wrapping_mul(u64::from(sector)),
        Query::Sector => u64::from(sector),
        Query::LastBlock if blocks > 0 => blocks - 1,
        Query::LastBlock => return Measurement::default(),
    };
    Measurement { value, valid: true }
}

/// Apple-managed startup disks need at least the first three whole blocks.
pub fn raw_blocks(size: u64, block_size: u64) -> u64 {
    if matches!(block_size, 512 | 4096) && size >= 3 * block_size {
        size / block_size
    } else {
        0
    }
}

pub fn raw_range(lba: u64, count: u32, total: u64) -> bool {
    count != 0 && lba < total && u64::from(count) <= total - lba
}
