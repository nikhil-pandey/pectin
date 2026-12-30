//! DMA ranges from drivers/usb/apple_usb_dma.cpp at 0fdb947d.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

const PAGE: u64 = 16 * 1024;
const MAX_DRAM: u64 = 16 << 30;

#[repr(C)]
pub struct Transfer {
    pub offset: u64,
    pub remaining: u64,
}

impl Transfer {
    pub fn new(total: u64, offset: u64, length: u64) -> Self {
        Self {
            offset,
            remaining: length.min(total.saturating_sub(offset)),
        }
    }

    fn take(&mut self, available: u64) -> u64 {
        let bytes = self.remaining.min(available);
        // A transfer is bounded by the descriptor's original length.
        self.offset = self.offset.wrapping_add(bytes);
        self.remaining -= bytes;
        bytes
    }
}

// The physical aperture is contiguous only within a kernel page. The native
// caller translates each page separately and maintains its cache lines.
#[repr(C)]
#[derive(Default)]
pub struct Pages {
    pub first_bytes: u32,
    pub full_pages: u32,
    pub last_bytes: u32,
}

pub fn pages(physical: u64, length: u64, transfer: Option<&mut Transfer>) -> Pages {
    // A descriptor consumes the clipped segment even if the physical range
    // is outside DRAM and the native caller must skip cache maintenance.
    let bytes = transfer.map_or(length, |cursor| cursor.take(length));
    if physical >= MAX_DRAM || bytes > MAX_DRAM - physical {
        return Pages::default();
    }
    let first = bytes.min(PAGE - physical % PAGE);
    let rest = bytes - first;
    // Even the full 16 GiB aperture spans only 2^20 pages.
    Pages {
        first_bytes: first as u32,
        full_pages: (rest / PAGE) as u32,
        last_bytes: (rest % PAGE) as u32,
    }
}

// The dedicated ring mapping must start on a page and cover the entire
// allocation. Zero signals that the native caller must reject the buffer.
pub fn capacity(address: usize, bytes: usize) -> usize {
    if address == 0 || !address.is_multiple_of(PAGE as usize) {
        return 0;
    }
    bytes.checked_next_multiple_of(PAGE as usize).unwrap_or(0)
}
