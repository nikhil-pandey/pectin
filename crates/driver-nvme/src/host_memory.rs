//! Host Memory Buffer allocation limits from drivers/storage/nvme/host_memory.hpp.
#![forbid(unsafe_code)]

use crate::controller::HostMemory;
use crate::pages::PAGE_SIZE;
use crate::queue::Command;
use pectin_platform_pcie::dma;

#[derive(Default)]
pub struct Plan {
    pub target: u64,
    pub minimum: u64,
    pub largest: u64,
    pub smallest: u64,
    pub entries: u32,
}

pub fn plan(
    preferred: u32,
    minimum: u32,
    descriptor_pages: u32,
    descriptors: u16,
    cap: u64,
) -> Plan {
    const PAGE: u64 = PAGE_SIZE as u64;
    const ENTRIES: u32 = PAGE_SIZE / 16;
    let target = (u64::from(preferred) * PAGE).min(cap) & !(PAGE - 1);
    let minimum = u64::from(minimum) * PAGE;
    let smallest = u64::from(descriptor_pages.max(2)) * PAGE;
    if target == 0 || target < minimum || target < smallest {
        return Plan::default();
    }
    let entries = if descriptors == 0 {
        ENTRIES
    } else {
        u32::from(descriptors).min(ENTRIES)
    };
    let mut largest = 4 << 20;
    while largest / 2 >= target && largest / 2 >= smallest {
        largest /= 2;
    }
    Plan {
        target,
        minimum,
        largest: largest.max(smallest),
        smallest,
        entries,
    }
}

pub fn usable(bytes: u64, minimum: u64) -> bool {
    bytes != 0 && bytes >= minimum
}

pub trait Allocator {
    fn list(&mut self) -> u64;
    fn chunk(&mut self, bytes: u64) -> u64;
    fn record(&mut self, address: u64, pages: u32);
    fn clear(&mut self);
    fn publish(&self);
    fn submit(&self, command: &mut Command) -> bool;
}

#[repr(u32)]
pub enum Offer {
    Disabled,
    NoList,
    Unavailable,
    Enabled,
}

// The descriptor list survives smaller allocation attempts. Each attempt
// starts with no chunks and keeps a partial allocation if it meets HMMIN.
pub fn offer(plan: &Plan, allocator: &mut impl Allocator) -> Offer {
    if plan.target == 0 {
        return Offer::Disabled;
    }
    let physical = allocator.list();
    if physical == 0 {
        return Offer::NoList;
    }
    let mut chunk = plan.largest;
    let mut bytes = 0;
    let mut entries = 0;
    while chunk >= plan.smallest {
        while bytes < plan.target && entries < plan.entries {
            let size = chunk.min(plan.target - bytes);
            if size < plan.smallest {
                break;
            }
            let address = allocator.chunk(size);
            if address == 0 {
                break;
            }
            allocator.record(dma(address), (size / u64::from(PAGE_SIZE)) as u32);
            bytes += size;
            entries += 1;
        }
        if bytes >= plan.target || usable(bytes, plan.minimum) {
            break;
        }
        allocator.clear();
        bytes = 0;
        entries = 0;
        chunk /= 2;
    }
    allocator.publish();
    if !usable(bytes, plan.minimum) {
        return Offer::Unavailable;
    }
    let memory = HostMemory {
        physical,
        pages: (bytes / u64::from(PAGE_SIZE)) as u32,
        entries,
    };
    if allocator.submit(&mut memory.command(false)) {
        Offer::Enabled
    } else {
        Offer::Unavailable
    }
}
