//! Decoder address plan. Native code retains all descriptors and table writes.
#![forbid(unsafe_code)]

const LEAF: u64 = 4096;
const HOST_PAGE: u64 = 16384;
const GUARD: u64 = 65536;
const RAM_END: u64 = 16 << 30;
const PTE_VALID: u32 = 1 << 28;

#[repr(C)]
pub struct Window {
    pub bytes: u64,
    pub next: u64,
}

// The service supplies bounded buffer sizes and a position in a 1 GiB
// aperture. Read-ahead padding maps the shared, read-only zero page.
pub fn window(start: u64, size: u64, pad: bool) -> Window {
    let bytes = size.next_multiple_of(LEAF);
    let padding = if pad { HOST_PAGE } else { 0 };
    let next = (start + bytes + padding + GUARD).next_multiple_of(GUARD);
    Window { bytes, next }
}

// A table needs only its first 4 KiB leaf. Buffer mappings validate the
// complete physical segment, even when the request ends within it.
pub fn segment(address: u64, length: u64, table: bool) -> u32 {
    if address == 0
        || !address.is_multiple_of(LEAF)
        || length < LEAF
        || address >= RAM_END
        || (!table && length > RAM_END - address)
    {
        return 0;
    }
    PTE_VALID | (address / LEAF) as u32
}
