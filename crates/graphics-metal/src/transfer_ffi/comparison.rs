//! Standalone block bounds check used only by tests/graphics/test_transfer.c.

use crate::transfer;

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
