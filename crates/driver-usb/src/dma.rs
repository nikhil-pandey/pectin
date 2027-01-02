//! DMA ranges and cache walks from drivers/usb/apple_usb_dma.cpp at 0fdb947d and 96b915a6.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

const PAGE: u64 = 16 * 1024;
const MAX_DRAM: u64 = 16 << 30;
const MAPPER_NONE: u32 = 0x800;
const WRITE_COMBINE_CACHE: u32 = 4;

// The physical aperture is contiguous only within each kernel page.
pub fn pages(mut physical: u64, mut length: u64, mut visit: impl FnMut(u64, u64)) {
    if physical >= MAX_DRAM || length > MAX_DRAM - physical {
        return;
    }
    while length != 0 {
        let bytes = length.min(PAGE - physical % PAGE);
        visit(physical, bytes);
        physical = physical.wrapping_add(bytes);
        length -= bytes;
    }
}

// A descriptor consumes each clipped segment even when it is outside DRAM
// and needs no cache maintenance. Only the descriptor path rejects address 0.
pub fn synchronize(
    total: u64,
    mut offset: u64,
    length: u64,
    mut next: impl FnMut(u64, u32) -> (u64, u64),
    mut visit: impl FnMut(u64, u64),
) -> bool {
    let mut remaining = length.min(total.saturating_sub(offset));
    while remaining != 0 {
        let (physical, available) = next(offset, MAPPER_NONE);
        if physical == 0 || available == 0 {
            return false;
        }
        let bytes = remaining.min(available);
        offset = offset.wrapping_add(bytes);
        remaining -= bytes;
        pages(physical, bytes, &mut visit);
    }
    true
}

// RP1 and the CPU share the xHCI rings without explicit synchronization.
// Map the entire dedicated allocation as write-combining memory.
pub fn ring(
    address: usize,
    capacity: usize,
    mut invalidate: impl FnMut(u64),
    remap: impl FnOnce(u64, u32) -> bool,
) -> bool {
    if address == 0 || !address.is_multiple_of(PAGE as usize) || capacity == 0 {
        return false;
    }
    let Some(length) = capacity.checked_next_multiple_of(PAGE as usize) else {
        return false;
    };
    // Flush dirty zero-fill, then invalidate lines fetched while the cache
    // attributes were changing, including on a failed remap.
    invalidate(length as u64);
    let success = remap(length as u64, WRITE_COMBINE_CACHE);
    invalidate(length as u64);
    success
}

pub fn lines(address: usize, length: u64, ctr: u64, mut visit: impl FnMut(usize)) {
    let line = 4usize << ((ctr >> 16) & 0xf);
    let mut cursor = address & !(line - 1);
    let end = address.wrapping_add(length as usize);
    while cursor < end {
        visit(cursor);
        cursor = cursor.wrapping_add(line);
    }
}
