//! Value-only exports for native/transfer.h. C retains the pointers to both sides of a transfer.
#![allow(
    unsafe_code,
    reason = "native/transfer.h declares the Metal plug-in symbols"
)]

use crate::transfer::{
    self, Blit, BlitError, BlockSize, BufferError, BufferPlan, Level, Region, Run, RunError, Span,
    Strides, Texture, Transfer,
};
use core::mem::{align_of, offset_of, size_of};

#[derive(Default)]
#[repr(C)]
struct Blocks {
    level: Level,
    region: Region,
}

const _: () = {
    assert!(
        size_of::<BlitError>() == 4 && size_of::<RunError>() == 4 && size_of::<BufferError>() == 4
    );
    assert!(size_of::<BlockSize>() == 2 && align_of::<BlockSize>() == 1);
    assert!(offset_of!(BlockSize, width) == 0 && offset_of!(BlockSize, height) == 1);
    assert!(size_of::<Level>() == 56 && align_of::<Level>() == 8);
    assert!(offset_of!(Level, capacity) == 0 && offset_of!(Level, offset) == 8);
    assert!(offset_of!(Level, pitch) == 16 && offset_of!(Level, pixel_bytes) == 24);
    assert!(offset_of!(Level, width) == 32 && offset_of!(Level, height) == 40);
    assert!(offset_of!(Level, planes) == 48);
    assert!(size_of::<Region>() == 48 && align_of::<Region>() == 8);
    assert!(offset_of!(Region, x) == 0 && offset_of!(Region, y) == 8);
    assert!(offset_of!(Region, z) == 16 && offset_of!(Region, width) == 24);
    assert!(offset_of!(Region, height) == 32 && offset_of!(Region, depth) == 40);
    assert!(size_of::<Strides>() == 16 && align_of::<Strides>() == 8);
    assert!(offset_of!(Strides, row) == 0 && offset_of!(Strides, plane) == 8);
    assert!(size_of::<Transfer>() == 64 && align_of::<Transfer>() == 8);
    assert!(offset_of!(Transfer, texture) == 0 && offset_of!(Transfer, host) == 16);
    assert!(offset_of!(Transfer, offset) == 32 && offset_of!(Transfer, bytes) == 40);
    assert!(offset_of!(Transfer, rows) == 48 && offset_of!(Transfer, planes) == 56);
    assert!(size_of::<Blocks>() == 104 && align_of::<Blocks>() == 8);
    assert!(offset_of!(Blocks, level) == 0 && offset_of!(Blocks, region) == 56);
    assert!(size_of::<Texture>() == 40 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, width) == 0 && offset_of!(Texture, height) == 8);
    assert!(offset_of!(Texture, images) == 16 && offset_of!(Texture, levels) == 24);
    assert!(offset_of!(Texture, volume) == 32);
    assert!(size_of::<Blit>() == 64 && align_of::<Blit>() == 8);
    assert!(offset_of!(Blit, width) == 0 && offset_of!(Blit, height) == 8);
    assert!(offset_of!(Blit, images) == 16 && offset_of!(Blit, first_image) == 24);
    assert!(offset_of!(Blit, columns) == 32 && offset_of!(Blit, rows) == 40);
    assert!(offset_of!(Blit, row_bytes) == 48 && offset_of!(Blit, error) == 56);
    assert!(size_of::<Run>() == 32 && align_of::<Run>() == 8);
    assert!(offset_of!(Run, source_level) == 0 && offset_of!(Run, destination_level) == 8);
    assert!(offset_of!(Run, levels) == 16 && offset_of!(Run, slices) == 24);
    assert!(size_of::<BufferPlan>() == 16 && align_of::<BufferPlan>() == 8);
    assert!(offset_of!(BufferPlan, pitch) == 0 && offset_of!(BufferPlan, error) == 8);
    assert!(size_of::<Span>() == 16 && align_of::<Span>() == 8);
    assert!(offset_of!(Span, offset) == 0 && offset_of!(Span, length) == 8);
};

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

// SAFETY: Unique native/transfer.h symbol. Only copied dimensions and C booleans cross.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_blit(
    texture: Texture,
    slice: usize,
    level: usize,
    region: Region,
    block: BlockSize,
    pixel_bytes: usize,
    two_plane: bool,
) -> Blit {
    texture.blit(slice, level, region, block, pixel_bytes, two_plane)
}

// SAFETY: Unique native/transfer.h symbol. Zero levels signals mismatched dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_matching_levels(source: Texture, destination: Texture) -> Run {
    source.matching(destination)
}

// SAFETY: Unique native/transfer.h symbol. The enum is output only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_check_run(
    run: Run,
    source: Texture,
    destination: Texture,
    source_slice: usize,
    destination_slice: usize,
) -> RunError {
    run.check(source, destination, source_slice, destination_slice)
}

// SAFETY: Unique native/transfer.h symbol. No buffer memory or ownership crosses the call.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_buffer_plan(
    host: Strides,
    offset: usize,
    length: usize,
    bytes: usize,
    rows: usize,
    depth: usize,
) -> BufferPlan {
    host.buffer(offset, length, bytes, rows, depth)
}

// SAFETY: Unique native/transfer.h symbol. The result describes a range relative to the texture.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_blit_span(
    level: Level,
    x: usize,
    y: usize,
    bytes: usize,
    rows: usize,
    block: BlockSize,
) -> Span {
    level.blit_span(x, y, bytes, rows, block)
}
