//! Synchronous texture and vertex borrows from native/sampling.h.
#![allow(
    unsafe_code,
    reason = "Metal ABI and partially initialized vertex storage"
)]

use crate::sampling::{
    Filter, Level, Samples, Sampling, Source, Storage, SurfaceLevels, Texture, Vertex,
};
use crate::texture::MAX_LEVELS;
use core::mem::{MaybeUninit, offset_of};

const _: () = {
    assert!(size_of::<Storage>() == 56 && align_of::<Storage>() == 8);
    assert!(offset_of!(Storage, base) == 0 && offset_of!(Storage, pitch) == 8);
    assert!(offset_of!(Storage, width) == 16 && offset_of!(Storage, height) == 24);
    assert!(offset_of!(Storage, levels) == 32 && offset_of!(Storage, offsets) == 40);
    assert!(offset_of!(Storage, pitches) == 48);
    assert!(size_of::<Level>() == 32 && align_of::<Level>() == 8);
    assert!(offset_of!(Level, offset) == 0 && offset_of!(Level, pitch) == 8);
    assert!(offset_of!(Level, width) == 16 && offset_of!(Level, height) == 24);
    assert!(size_of::<SurfaceLevels>() == 40 && align_of::<SurfaceLevels>() == 4);
    assert!(offset_of!(SurfaceLevels, offset) == 0 && offset_of!(SurfaceLevels, width) == 4);
    assert!(offset_of!(SurfaceLevels, height) == 8 && offset_of!(SurfaceLevels, pitch) == 12);
    assert!(
        offset_of!(SurfaceLevels, next_offset) == 16 && offset_of!(SurfaceLevels, next_width) == 20
    );
    assert!(
        offset_of!(SurfaceLevels, next_height) == 24 && offset_of!(SurfaceLevels, next_pitch) == 28
    );
    assert!(offset_of!(SurfaceLevels, mix) == 32 && offset_of!(SurfaceLevels, valid) == 36);
    assert!(size_of::<Filter>() == 20 && align_of::<Filter>() == 4);
    assert!(offset_of!(Filter, normalized) == 0 && offset_of!(Filter, linear) == 4);
    assert!(offset_of!(Filter, min_linear) == 8 && offset_of!(Filter, mag_linear) == 9);
    assert!(offset_of!(Filter, mip) == 10 && offset_of!(Filter, valid) == 11);
    assert!(offset_of!(Filter, min_lod) == 12 && offset_of!(Filter, max_lod) == 16);
    assert!(size_of::<Source>() == 128 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, storage) == 0 && offset_of!(Source, bytes) == 56);
    assert!(offset_of!(Source, pixel) == 64 && offset_of!(Source, bpp) == 72);
    assert!(offset_of!(Source, alpha) == 80 && offset_of!(Source, alpha_pitch) == 88);
    assert!(offset_of!(Source, alpha_len) == 96 && offset_of!(Source, filter) == 104);
    assert!(size_of::<Sampling>() == 7 && align_of::<Sampling>() == 1);
    assert!(offset_of!(Sampling, bind) == 0 && offset_of!(Sampling, required) == 2);
    assert!(offset_of!(Sampling, filtered) == 4 && offset_of!(Sampling, alpha_only) == 5);
    assert!(offset_of!(Sampling, linear) == 6);
    assert!(size_of::<Samples>() == 3 && align_of::<Samples>() == 1);
    assert!(offset_of!(Samples, has) == 0 && offset_of!(Samples, missing) == 2);
    assert!(size_of::<Texture>() == 88 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, base) == 0 && offset_of!(Texture, pitch) == 8);
    assert!(offset_of!(Texture, len) == 16 && offset_of!(Texture, width) == 24);
    assert!(offset_of!(Texture, height) == 28 && offset_of!(Texture, pixel) == 32);
    assert!(offset_of!(Texture, alpha) == 40 && offset_of!(Texture, alpha_pitch) == 48);
    assert!(offset_of!(Texture, alpha_len) == 56 && offset_of!(Texture, normalized) == 64);
    assert!(offset_of!(Texture, linear) == 68 && offset_of!(Texture, level) == 72);
    assert!(offset_of!(Texture, mix) == 76 && offset_of!(Texture, alpha_only) == 80);
    assert!(size_of::<Vertex>() == 40 && align_of::<Vertex>() == 4);
    assert!(offset_of!(Vertex, x) == 0 && offset_of!(Vertex, y) == 4);
    assert!(offset_of!(Vertex, uv) == 8 && offset_of!(Vertex, color) == 24);
};

// SAFETY: Unique native/sampling.h entry. The mip arrays and separate
// exclusive output live through this call. Failure leaves output untouched.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_level(
    storage: Storage<'_>,
    index: usize,
    out: &mut MaybeUninit<Level>,
) -> bool {
    let Some(level) = storage.level(index) else {
        return false;
    };
    out.write(level);
    true
}

// SAFETY: Unique native/sampling.h entry with separate, exclusive AIR
// descriptor fields. Only the selected prefix of each array is written.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_bind_mips(
    storage: Storage<'_>,
    base: u32,
    pitch: u32,
    levels: &mut MaybeUninit<u32>,
    offsets: &mut [MaybeUninit<u32>; MAX_LEVELS],
    pitches: &mut [MaybeUninit<u32>; MAX_LEVELS],
) {
    storage.bind(base, pitch, levels, offsets, pitches)
}

// SAFETY: Unique native/sampling.h entry borrowing the immutable mip tables.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_surface_levels(
    storage: Storage<'_>,
    base: u32,
    index: usize,
    mix: f32,
) -> SurfaceLevels {
    storage.surface(base, index, mix)
}

/// # Safety
/// The draw lends count live vertex slots and validity bytes. Each accepted
/// vertex has initialized screen and texture coordinates. Both zeroed texture
/// records are exclusive and disjoint from immutable inputs and mip tables.
// SAFETY: Sole definition of the corresponding native/sampling.h entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_window_sample(
    sampling: Sampling,
    first: Option<&Source<'_>>,
    second: Option<&Source<'_>>,
    out0: &mut Texture,
    out1: &mut Texture,
    maximum: f32,
    vertices: *const MaybeUninit<Vertex>,
    validity: *const u8,
    count: usize,
    primitive: usize,
) -> Samples {
    // SAFETY: _rvDraw supplies aligned, nonnull stack or heap arrays of
    // count elements. Count is capped at 65536 before up to 6x expansion.
    let (vertices, validity) = unsafe {
        (
            core::slice::from_raw_parts(vertices, count),
            core::slice::from_raw_parts(validity, count),
        )
    };
    let stride = if primitive == 3 { 3 } else { 1 };
    let triangles = vertices
        .array_windows::<3>()
        .zip(validity.array_windows::<3>())
        .step_by(stride)
        .filter_map(|(triangle, mask)| {
            if mask.contains(&0) {
                return None;
            }
            // SAFETY: All three vertices passed their validity checks.
            // The unused color lanes may remain uninitialized.
            Some(triangle.each_ref().map(|v| unsafe { v.assume_init_ref() }))
        });
    sampling.sample([first, second], [out0, out1], maximum, triangles)
}
