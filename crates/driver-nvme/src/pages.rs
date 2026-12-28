//! Physical region pages from drivers/storage/nvme/pages.hpp.
#![forbid(unsafe_code)]

pub const PAGE_SIZE: u32 = 4096;
pub const LIST_CAPACITY: u32 = PAGE_SIZE / 8;
const MAX_BYTES: u32 = PAGE_SIZE * LIST_CAPACITY;

pub fn supports_pages(cap_high: u32) -> bool {
    // CC.MPS is zero, so CAP.MPSMIN must allow 4 KiB pages.
    (cap_high >> 16) & 15 == 0
}

pub fn transfer_limit(mdts: u8) -> u32 {
    if mdts == 0 {
        return MAX_BYTES;
    }
    let mut size = PAGE_SIZE;
    for _ in 0..mdts {
        if size == MAX_BYTES {
            break;
        }
        size *= 2;
    }
    size
}

#[repr(C)]
pub struct Pages {
    pub first: u64,
    pub count: u32,
    pub valid: bool,
}

impl Pages {
    pub fn append(
        mut self,
        mut address: u64,
        mut length: u64,
        last: bool,
        mut store: impl FnMut(u32, u64),
    ) -> Self {
        const MASK: u64 = PAGE_SIZE as u64 - 1;
        // Only PRP1 may carry an offset. Only the last segment may end mid-page.
        if length == 0
            || (self.count != 0 && address & MASK != 0)
            || (!last && address.wrapping_add(length) & MASK != 0)
        {
            return self;
        }
        loop {
            if self.count > LIST_CAPACITY {
                // The original preserves the written prefix on exhaustion.
                return self;
            }
            if self.count == 0 {
                self.first = address;
            } else {
                store(self.count - 1, address);
            }
            self.count += 1;
            let room = u64::from(PAGE_SIZE) - (address & MASK);
            if length <= room {
                self.valid = true;
                return self;
            }
            address = address.wrapping_add(room);
            length -= room;
        }
    }
}

pub fn uses_list(count: u32) -> bool {
    count > 2
}

pub fn second(count: u32, list_address: u64, read_first: impl FnOnce() -> u64) -> u64 {
    if uses_list(count) {
        list_address
    } else if count == 2 {
        read_first()
    } else {
        0
    }
}
