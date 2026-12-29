//! Discard and unmap ranges from drivers/storage/nvme/nvme_bcm2712.cpp.
#![forbid(unsafe_code)]

use crate::io::{self, Port};
use crate::queue::Command;
use pectin_platform_pcie::dma;

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Extent {
    pub start: u64,
    pub blocks: u64,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Range {
    pub attributes: u32,
    pub blocks: u32,
    pub start: u64,
}

impl Iterator for Extent {
    type Item = Range;

    fn next(&mut self) -> Option<Range> {
        if self.blocks == 0 {
            return None;
        }
        let blocks = self.blocks.min(u64::from(u32::MAX));
        let range = Range {
            attributes: 0,
            blocks: blocks as u32,
            start: self.start,
        };
        self.start = self.start.wrapping_add(blocks);
        self.blocks -= blocks;
        Some(range)
    }
}

pub trait Device {
    type Queue: Port;
    /// A successful publication reserves the DMA page on the returned controller.
    fn publish(&self, batch: &[Range]) -> Option<(Self::Queue, u64)>;
    fn release(&self, queue: Self::Queue, success: bool);
}

fn send(io: &impl Device, batch: &[Range]) -> bool {
    let Some((queue, physical)) = io.publish(batch) else {
        return false;
    };
    let mut command = Command::deallocate(dma(physical), batch.len() as u32);
    let success = io::command(&queue, &mut command);
    // The DMA page must also be released on failed command slot acquisition.
    io.release(queue, success);
    success
}

// Discard checks each chunk against the live drive. An oversized request may already
// have submitted a valid prefix before the first out-of-bounds chunk.
pub fn discard(mut extent: Extent, capacity: impl Fn() -> u64, io: &impl Device) -> bool {
    extent.all(|range| {
        let total = capacity();
        range.start < total && u64::from(range.blocks) <= total - range.start && send(io, &[range])
    })
}

pub fn unmap(extents: &[Extent], total: u64, io: &impl Device) -> bool {
    let mut batch = [Range::default(); 64];
    let mut count = 0;
    for &extent in extents {
        if extent.blocks == 0 {
            continue;
        }
        // Validate the entire extent before appending any of it. On error,
        // abandon the pending partial batch and leave earlier submissions intact.
        if extent.start >= total || extent.blocks > total - extent.start {
            return false;
        }
        for range in extent {
            let Some(slot) = batch.get_mut(count) else {
                return false;
            };
            *slot = range;
            count += 1;
            if count == batch.len() {
                if !send(io, &batch) {
                    return false;
                }
                count = 0;
            }
        }
    }
    count == 0 || batch.get(..count).is_some_and(|ranges| send(io, ranges))
}
