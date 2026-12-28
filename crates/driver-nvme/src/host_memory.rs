//! Host Memory Buffer allocation limits from drivers/storage/nvme/host_memory.hpp.
#![forbid(unsafe_code)]

use crate::pages::PAGE_SIZE;

#[derive(Default)]
#[repr(C)]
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
