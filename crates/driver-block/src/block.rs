//! Block transfers and media reports from drivers/storage at fa7c578.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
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

pub enum Path {
    Offline,
    Buffered,
    Direct,
}

/// The same physical runs consumed by driver-sdhci's descriptor builder.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Segment {
    pub address: u64,
    pub bytes: u32,
}

pub trait Scatter {
    fn path(&self) -> Path;
    fn segment(&self, offset: u64) -> (u64, u64);
    fn submit(&self, chunk: Chunk, segments: &[Segment]) -> bool;
}

// Match kMaxAdmaDescs in sdhci_bcm2712.cpp. Keep the run list on the stack
// only while the controller tries direct DMA for this chunk.
#[inline(never)]
fn scatter(io: &impl Scatter, chunk: Chunk, write: bool) -> bool {
    let mut segments = [Segment::default(); 128];
    let mut offset = 0;
    for (index, segment) in segments.iter_mut().enumerate() {
        let (address, length) = io.segment(chunk.offset.wrapping_add(offset));
        if address == 0 || length == 0 || !direct(address, write) {
            return false;
        }
        let bytes = length.min(chunk.bytes - offset);
        *segment = Segment {
            address,
            bytes: bytes as u32,
        };
        offset += bytes;
        if offset == chunk.bytes {
            return segments
                .get(..=index)
                .is_some_and(|runs| io.submit(chunk, runs));
        }
    }
    false
}

/// An offline SD card ends the request. A failed direct transfer still gets
/// its buffered attempt. Writes copy in before DMA and reads copy out after.
pub fn transfer(
    chunk: Chunk,
    write: bool,
    io: &impl Scatter,
    copy: impl FnOnce(u64, u64) -> bool,
    device: impl FnOnce(Chunk) -> bool,
) -> bool {
    match io.path() {
        Path::Offline => return false,
        Path::Direct if scatter(io, chunk, write) => return true,
        Path::Buffered | Path::Direct => {}
    }
    buffered(chunk, write, copy, device)
}

/// Keep native copy and device effects in the request's direction order.
pub fn buffered(
    chunk: Chunk,
    write: bool,
    copy: impl FnOnce(u64, u64) -> bool,
    device: impl FnOnce(Chunk) -> bool,
) -> bool {
    if write {
        return copy(chunk.offset, chunk.bytes) && device(chunk);
    }
    device(chunk) && copy(chunk.offset, chunk.bytes)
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
