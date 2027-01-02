//! ADMA2, block commands and card geometry from drivers/storage/sdhci/transfer.hpp at fa7c578.
#![forbid(unsafe_code)]

pub use pectin_driver_block::block::Segment;

#[cfg(test)]
mod tests;

// Buffered retries from sdhci_bcm2712.cpp at fb64a6e. The controller lock
// holds the negotiated mode stable throughout these attempts.
#[derive(Clone, Copy)]
pub struct Attempt {
    pub adma: bool,
    pub retune: bool,
}

pub struct TransferPlan {
    pub attempts: [Attempt; 3],
    pub stop: bool,
}

pub fn attempts(can_adma: bool, blocks: u32, low_voltage: bool, mhz: u32) -> TransferPlan {
    let first = Attempt {
        adma: can_adma,
        retune: low_voltage && mhz >= 100,
    };
    let last = Attempt {
        adma: false,
        retune: false,
    };
    TransferPlan {
        attempts: [first, first, last],
        // Even the last failed attempt needs CMD12 for multiple blocks.
        stop: blocks > 1,
    }
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Descriptor {
    pub control: u32,
    pub low: u32,
    pub high: u32,
}

// One 96-bit descriptor per 64 KiB or shorter run. A full run encodes as length zero.
// Keep the already emitted prefix even if the table or segment list runs out.
pub fn describe(
    segments: &[Segment],
    mut bytes: u32,
    mut emit: impl FnMut(Descriptor) -> bool,
) -> u32 {
    let mut emitted = 0;
    for segment in segments {
        if bytes == 0 {
            break;
        }
        let take = segment.bytes.min(bytes);
        let mut offset = 0;
        while offset < take {
            let length = (take - offset).min(65536);
            let address = segment.address.wrapping_add(u64::from(offset));
            bytes -= length;
            let flags = if bytes == 0 { 0x23 } else { 0x21 };
            if !emit(Descriptor {
                control: (length << 16) | flags,
                low: address as u32,
                high: (address >> 32) as u32,
            }) {
                return 0;
            }
            offset += length;
            emitted += 1;
        }
    }
    if bytes == 0 { emitted } else { 0 }
}

pub struct Transfer {
    pub size_count: u32,
    pub argument: u32,
    pub auto_count: u32,
    pub command: u32,
}

pub const PIO: u32 = 0;
pub const ADMA: u32 = 1;
pub const ADMA_COUNTED: u32 = 2;

pub fn transfer(lba: u64, blocks: u32, read: bool, high_capacity: bool, path: u32) -> Transfer {
    let multiple = blocks > 1;
    let counted = multiple && path == ADMA_COUNTED;
    let mut mode = u32::from(path != PIO);
    if read {
        mode |= 16;
    }
    if multiple {
        // Multi-block, block count enabled, Auto CMD23 or Auto CMD12.
        mode |= 32 | 2 | if counted { 8 } else { 4 };
    }
    let index = if read { 17 } else { 24 } + u32::from(multiple);
    Transfer {
        size_count: (blocks << 16) | 0x7200,
        argument: if high_capacity {
            lba as u32
        } else {
            (lba as u32) << 9
        },
        auto_count: if counted { blocks } else { 0 },
        command: (index << 24) | (0x3a << 16) | mode,
    }
}

// The controller omits the CRC and end bit. CSD[127:8] starts at RESP bit 119.
pub fn version(high: u32) -> u32 {
    (high >> 22) & 3
}

pub fn capacity(word1: u32, word2: u32, word3: u32) -> u64 {
    if version(word3) == 1 {
        let size = (word1 >> 8) & 0x3f_ffff;
        return (u64::from(size) + 1) << 19;
    }
    // The original reader applies the v1 formula to every other structure value.
    let size = ((word1 >> 22) | (word2 << 10)) & 0xfff;
    let multiplier = (word1 >> 7) & 7;
    let read_block_length = (word2 >> 8) & 15;
    (u64::from(size) + 1) << (multiplier + 2 + read_block_length)
}

pub const fn internal_clock(source: u32, target: u32) -> u32 {
    if target == 0 {
        return 0;
    }
    let divisor = if source > target {
        let requested = 1 + (source - 1) / target / 2;
        // The divider spans ten bits. Keep the clamp usable in constant expressions.
        if requested > 1023 { 1023 } else { requested }
    } else {
        0
    };
    1 | ((divisor & 255) << 8) | ((divisor >> 8) << 6)
}
