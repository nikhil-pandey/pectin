//! Exports for native/transfer.h and native/blit.h. Metal owns both mappings.
#![allow(
    unsafe_code,
    reason = "native/transfer.h and native/blit.h declare the Metal plug-in symbols"
)]

use crate::sampling::Storage;
use crate::transfer::{
    Blit, BlitError, BlitMemory, BlitRows, BlockSize, BufferError, BufferPlan, BufferRegion,
    ByteRange, CopyChunk, CopyRows, Fill, GpuMemory, HostTexture, HostTransfer, Region, Run,
    RunError, Strides, Texture, TfuJob, Transfer,
};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(
        size_of::<BlitError>() == 4 && size_of::<RunError>() == 4 && size_of::<BufferError>() == 4
    );
    assert!(size_of::<BlockSize>() == 2 && align_of::<BlockSize>() == 1);
    assert!(offset_of!(BlockSize, width) == 0 && offset_of!(BlockSize, height) == 1);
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
    assert!(size_of::<HostTexture>() == 96 && align_of::<HostTexture>() == 8);
    assert!(offset_of!(HostTexture, storage) == 0 && offset_of!(HostTexture, capacity) == 56);
    assert!(
        offset_of!(HostTexture, base_offset) == 64 && offset_of!(HostTexture, pixel_bytes) == 72
    );
    assert!(offset_of!(HostTexture, images) == 80 && offset_of!(HostTexture, block) == 88);
    assert!(offset_of!(HostTexture, volume) == 90);
    assert!(size_of::<HostTransfer>() == 112 && align_of::<HostTransfer>() == 8);
    assert!(offset_of!(HostTransfer, plan) == 0 && offset_of!(HostTransfer, region) == 64);
    assert!(size_of::<Texture>() == 40 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, width) == 0 && offset_of!(Texture, height) == 8);
    assert!(offset_of!(Texture, images) == 16 && offset_of!(Texture, levels) == 24);
    assert!(offset_of!(Texture, volume) == 32);
    assert!(size_of::<Blit>() == 80 && align_of::<Blit>() == 8);
    assert!(offset_of!(Blit, width) == 0 && offset_of!(Blit, height) == 8);
    assert!(offset_of!(Blit, images) == 16 && offset_of!(Blit, first_image) == 24);
    assert!(offset_of!(Blit, columns) == 32 && offset_of!(Blit, rows) == 40);
    assert!(offset_of!(Blit, row_bytes) == 48 && offset_of!(Blit, error) == 56);
    assert!(offset_of!(Blit, base_image) == 60 && offset_of!(Blit, tfu) == 61);
    assert!(offset_of!(Blit, buffer) == 64);
    assert!(size_of::<Run>() == 32 && align_of::<Run>() == 8);
    assert!(offset_of!(Run, source_level) == 0 && offset_of!(Run, destination_level) == 8);
    assert!(offset_of!(Run, levels) == 16 && offset_of!(Run, slices) == 24);
    assert!(size_of::<BufferPlan>() == 16 && align_of::<BufferPlan>() == 8);
    assert!(offset_of!(BufferPlan, pitch) == 0 && offset_of!(BufferPlan, error) == 8);
    assert!(size_of::<BufferRegion>() == 32 && align_of::<BufferRegion>() == 8);
    assert!(offset_of!(BufferRegion, strides) == 0 && offset_of!(BufferRegion, offset) == 16);
    assert!(offset_of!(BufferRegion, length) == 24);
    assert!(size_of::<BlitMemory>() == 32 && align_of::<BlitMemory>() == 8);
    assert!(offset_of!(BlitMemory, offset) == 0 && offset_of!(BlitMemory, length) == 8);
    assert!(offset_of!(BlitMemory, pitch) == 16 && offset_of!(BlitMemory, valid) == 24);
    assert!(size_of::<BlitRows>() == 40 && align_of::<BlitRows>() == 8);
    assert!(offset_of!(BlitRows, x) == 0 && offset_of!(BlitRows, y) == 8);
    assert!(offset_of!(BlitRows, bytes) == 16 && offset_of!(BlitRows, rows) == 24);
    assert!(offset_of!(BlitRows, pixel_bytes) == 32);
    assert!(size_of::<GpuMemory>() == 24 && align_of::<GpuMemory>() == 8);
    assert!(offset_of!(GpuMemory, handle) == 0 && offset_of!(GpuMemory, address) == 4);
    assert!(offset_of!(GpuMemory, offset) == 8 && offset_of!(GpuMemory, pitch) == 16);
    assert!(size_of::<TfuJob>() == 48 && align_of::<TfuJob>() == 4);
    assert!(offset_of!(TfuJob, icfg) == 0 && offset_of!(TfuJob, iia) == 4);
    assert!(offset_of!(TfuJob, iis) == 8 && offset_of!(TfuJob, ica) == 12);
    assert!(offset_of!(TfuJob, iua) == 16 && offset_of!(TfuJob, ioa) == 20);
    assert!(offset_of!(TfuJob, ios) == 24 && offset_of!(TfuJob, ioc) == 28);
    assert!(offset_of!(TfuJob, coef) == 32);
    assert!(size_of::<ByteRange>() == 16 && align_of::<ByteRange>() == 8);
    assert!(offset_of!(ByteRange, offset) == 0 && offset_of!(ByteRange, length) == 8);
    assert!(size_of::<Fill>() == 48 && align_of::<Fill>() == 8);
    assert!(offset_of!(Fill, offset) == 0 && offset_of!(Fill, words) == 8);
    assert!(offset_of!(Fill, parameters) == 16 && offset_of!(Fill, next) == 32);
    assert!(size_of::<CopyRows>() == 48 && align_of::<CopyRows>() == 8);
    assert!(offset_of!(CopyRows, destination) == 0 && offset_of!(CopyRows, destination_pitch) == 8);
    assert!(offset_of!(CopyRows, source) == 16 && offset_of!(CopyRows, source_pitch) == 24);
    assert!(offset_of!(CopyRows, bytes) == 32 && offset_of!(CopyRows, rows) == 40);
    assert!(size_of::<CopyChunk>() == 64 && align_of::<CopyChunk>() == 8);
    assert!(offset_of!(CopyChunk, destination) == 0 && offset_of!(CopyChunk, source) == 8);
    assert!(offset_of!(CopyChunk, parameters) == 16 && offset_of!(CopyChunk, next_row) == 48);
    assert!(offset_of!(CopyChunk, next_column) == 56);
};

// SAFETY: Unique native/blit.h symbol. The texture lends both initialized mip tables
// for this call. Zero bytes signals failure before the caller forms a pointer.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_host_transfer(
    texture: HostTexture<'_>,
    index: usize,
    slice: usize,
    region: Region,
    host: Strides,
) -> HostTransfer {
    texture
        .access(index, slice, region, host)
        .unwrap_or_default()
}

/// # Safety
/// Lend the successful, unchanged host transfer plan and both live mappings.
/// The texture pointer is the allocation base. Each copy requires readable
/// source bytes and disjoint writable destination bytes, as for memcpy.
// SAFETY: Unique native/transfer.h definition for transfer_texture in device.m.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_copy_rows(
    plan: &Transfer,
    destination: *mut u8,
    source: *const u8,
    upload: bool,
) {
    plan.copy_rows(upload, |dst, src, bytes| {
        // SAFETY: Both offsets and the length fit the planned spans. Keep raw
        // pointers because different rows may alias across the two mappings.
        unsafe { core::ptr::copy_nonoverlapping(source.add(src), destination.add(dst), bytes) };
    });
}

// SAFETY: Unique native/transfer.h symbol. A non-null buffer description is an
// immutable stack record borrowed for the call. No buffer memory crosses.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_blit(
    texture: Texture,
    slice: usize,
    level: usize,
    region: Region,
    block: BlockSize,
    pixel_bytes: usize,
    two_plane: bool,
    buffer: Option<&BufferRegion>,
) -> Blit {
    texture
        .blit(slice, level, region, block, pixel_bytes, two_plane)
        .with_buffer(buffer, region.depth)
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

// SAFETY: Unique native/blit.h symbol. The texture lends both initialized mip tables
// for this call. Only a valid result describes an offset relative to the texture.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_blit_memory(
    storage: Storage<'_>,
    level: usize,
    region: BlitRows,
    block: BlockSize,
) -> BlitMemory {
    storage
        .blit_memory(level, region, block)
        .unwrap_or_default()
}

// SAFETY: Unique native/blit.h symbol. The GPU addresses are copied, never dereferenced.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_buffer_tfu(
    source: GpuMemory,
    destination: GpuMemory,
    size: usize,
) -> TfuJob {
    TfuJob::buffer(source, destination, size).unwrap_or_default()
}

// SAFETY: Unique native/blit.h symbol. Both images and row pitches are copied values.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_texture_tfu(
    source: GpuMemory,
    destination: GpuMemory,
    width: usize,
    height: usize,
) -> TfuJob {
    TfuJob::texture(source, destination, width, height).unwrap_or_default()
}

// SAFETY: Unique native/blit.h symbol. The presenter retains the mapped scanout.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_scanout_tfu(
    source: u32,
    destination: u32,
    source_pitch: usize,
    destination_pitch: usize,
    width: u32,
    height: u32,
) -> TfuJob {
    TfuJob::raster(
        source,
        destination,
        source_pitch,
        destination_pitch,
        width,
        height,
    )
}

// SAFETY: Unique native/blit.h symbol. No buffer contents cross the call.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_buffer_range(range: ByteRange, capacity: usize) -> bool {
    range.fits(capacity)
}

// SAFETY: Unique native/blit.h symbol. The caller copies the returned shader arguments.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fill_chunk(range: ByteRange, value: u8) -> Fill {
    range.fill(value)
}

// SAFETY: Unique native/blit.h symbol. Both bindings are integer offsets.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_copy_chunk(copy: CopyRows, row: usize, column: usize) -> CopyChunk {
    copy.chunk(row, column)
}
