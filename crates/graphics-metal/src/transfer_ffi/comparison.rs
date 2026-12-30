//! Standalone planning steps used only by tests/graphics/test_transfer.c.

use crate::transfer::{self, BlockSize, Level, Region, Strides, Transfer};
use core::mem::offset_of;

#[derive(Default)]
#[repr(C)]
struct Blocks {
    level: Level,
    region: Region,
}

const _: () = {
    assert!(size_of::<Blocks>() == 104 && align_of::<Blocks>() == 8);
    assert!(offset_of!(Blocks, level) == 0 && offset_of!(Blocks, region) == 56);
};

// SAFETY: Unique native/transfer.h symbol. The caller copies back only a nonzero-width result.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_blocks(level: Level, region: Region, block: BlockSize) -> Blocks {
    match region.into_blocks(level, block) {
        Some((level, region)) => Blocks { level, region },
        None => Blocks::default(),
    }
}

// SAFETY: Unique native/transfer.h symbol. Zero bytes signals failure before C forms a pointer.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_transfer(level: Level, region: Region, host: Strides) -> Transfer {
    region.transfer(level, host).unwrap_or_default()
}

// SAFETY: Unique native/transfer.h symbol. Arguments are scalar values.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_block_range(
    origin: usize,
    extent: usize,
    limit: usize,
    side: usize,
) -> bool {
    transfer::block_range(origin, extent, limit, side)
}
