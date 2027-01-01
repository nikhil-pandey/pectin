//! Fixed pass records shared with native/fixed_pass.h and drivers/gpu/jobs.h.
#![allow(
    unsafe_code,
    reason = "Metal renderer exports and one borrowed dependency array"
)]

use crate::fixed_pass::{Batch, Job, Submission, Target, Tiles, Window};
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Target>() == 40 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, address) == 0 && offset_of!(Target, handle) == 4);
    assert!(offset_of!(Target, width) == 8 && offset_of!(Target, height) == 16);
    assert!(offset_of!(Target, pitch) == 24 && offset_of!(Target, clear) == 32);
    assert!(offset_of!(Target, load) == 36 && offset_of!(Target, depth) == 37);
    assert!(size_of::<Window>() == 16 && align_of::<Window>() == 4);
    assert!(offset_of!(Window, x) == 0 && offset_of!(Window, y) == 4);
    assert!(offset_of!(Window, width) == 8 && offset_of!(Window, height) == 12);
    assert!(size_of::<Tiles>() == 24 && align_of::<Tiles>() == 4);
    assert!(offset_of!(Tiles, grid) == 8);
    assert!(offset_of!(Tiles, columns) == 0 && offset_of!(Tiles, rows) == 4);
    assert!(size_of::<Submission>() == 56 && align_of::<Submission>() == 4);
    assert!(offset_of!(Submission, binning) == 0 && offset_of!(Submission, rendering) == 4);
    assert!(offset_of!(Submission, indirect) == 8 && offset_of!(Submission, vertices) == 12);
    assert!(offset_of!(Submission, bcl_start) == 16 && offset_of!(Submission, bcl_bytes) == 20);
    assert!(offset_of!(Submission, rcl_start) == 24 && offset_of!(Submission, rcl_bytes) == 28);
    assert!(offset_of!(Submission, tiles) == 32 && offset_of!(Submission, tile_bytes) == 36);
    assert!(offset_of!(Submission, tile_state) == 40 && offset_of!(Submission, draws) == 44);
    assert!(
        offset_of!(Submission, vertex_bytes) == 48
            && offset_of!(Submission, dependency_count) == 52
    );
    assert!(size_of::<Job>() == 28 && align_of::<Job>() == 4);
    assert!(offset_of!(Job, bcl_start) == 0 && offset_of!(Job, bcl_end) == 4);
    assert!(offset_of!(Job, rcl_start) == 8 && offset_of!(Job, rcl_end) == 12);
    assert!(offset_of!(Job, qma) == 16 && offset_of!(Job, qms) == 20 && offset_of!(Job, qts) == 24);
    assert!(size_of::<Batch>() == 180 && align_of::<Batch>() == 4);
    assert!(offset_of!(Batch, cl) == 0 && offset_of!(Batch, pre_sync_count) == 28);
    assert!(offset_of!(Batch, post_sync_count) == 32 && offset_of!(Batch, pre_sync_handles) == 36);
    assert!(offset_of!(Batch, post_sync_handles) == 164);
};

// SAFETY: Unique target validation entry with a copied render target.
#[unsafe(no_mangle)]
extern "C" fn pectin_valid_target(target: Target) -> bool {
    target.valid()
}

#[cfg(feature = "comparison")]
// SAFETY: The comparison fixture supplies two complete targets by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_same_storage(a: Target, b: Target) -> bool {
    a.same_storage(&b)
}

// SAFETY: Unique clipping entry with copied target and window fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_clip(target: Target, window: Window) -> Window {
    target.clip(window)
}

// SAFETY: Unique fixed tile dimensions entry with a copied target.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_tiles(target: Target) -> Tiles {
    target.tiles()
}

/// # Safety
/// The renderer must lend its initialized dependency array, unchanged until return.
// SAFETY: Unique native/fixed_pass.h entry. Only copied handles enter the returned batch.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_batch(
    submission: Submission,
    target: Target,
    dependencies: &[u32; 28],
) -> Batch {
    submission.batch(&target, dependencies)
}
