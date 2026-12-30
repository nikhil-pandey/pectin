//! Synchronous texture and vertex borrows from native/sampling.h.
#![allow(
    unsafe_code,
    reason = "Metal ABI and partially initialized vertex storage"
)]

use crate::sampling::{
    Binding, Filter, Level, Mirror, MirrorPlan, MirrorSource, Samples, Sampling, Source, Storage,
    SurfaceLevels, Texture, Vertex, View,
};
use core::mem::{MaybeUninit, offset_of};

const _: () = {
    assert!(size_of::<Storage>() == 56 && align_of::<Storage>() == 8);
    assert!(offset_of!(Storage, base) == 0 && offset_of!(Storage, pitch) == 8);
    assert!(offset_of!(Storage, width) == 16 && offset_of!(Storage, height) == 24);
    assert!(offset_of!(Storage, levels) == 32 && offset_of!(Storage, offsets) == 40);
    assert!(offset_of!(Storage, pitches) == 48);
    assert!(size_of::<Binding>() == 184 && align_of::<Binding>() == 8);
    assert!(offset_of!(Binding, handle) == 0 && offset_of!(Binding, va) == 4);
    assert!(offset_of!(Binding, offset) == 8 && offset_of!(Binding, width) == 12);
    assert!(offset_of!(Binding, height) == 16 && offset_of!(Binding, pitch) == 20);
    assert!(offset_of!(Binding, pixel_format) == 24 && offset_of!(Binding, swizzle) == 28);
    assert!(offset_of!(Binding, kind) == 32 && offset_of!(Binding, layers) == 36);
    assert!(offset_of!(Binding, levels) == 40 && offset_of!(Binding, level_offset) == 44);
    assert!(offset_of!(Binding, level_pitch) == 104 && offset_of!(Binding, generation) == 168);
    assert!(offset_of!(Binding, gpu_clean) == 176 && offset_of!(Binding, no_post_sync) == 177);
    assert!(offset_of!(Binding, owned_bo) == 178 && offset_of!(Binding, surface_id) == 180);
    assert!(size_of::<MirrorSource>() == 48 && align_of::<MirrorSource>() == 8);
    assert!(offset_of!(MirrorSource, pitch) == 0 && offset_of!(MirrorSource, height) == 8);
    assert!(offset_of!(MirrorSource, capacity) == 16 && offset_of!(MirrorSource, depth) == 24);
    assert!(offset_of!(MirrorSource, images) == 32 && offset_of!(MirrorSource, kind) == 40);
    assert!(
        offset_of!(MirrorSource, block_height) == 41 && offset_of!(MirrorSource, contents) == 42
    );
    assert!(offset_of!(MirrorSource, imported) == 43 && offset_of!(MirrorSource, parent) == 44);
    assert!(offset_of!(MirrorSource, backed) == 45 && offset_of!(MirrorSource, connected) == 46);
    assert!(offset_of!(MirrorSource, allocated) == 47);
    assert!(size_of::<MirrorPlan>() == 16 && align_of::<MirrorPlan>() == 8);
    assert!(offset_of!(MirrorPlan, bytes) == 0 && offset_of!(MirrorPlan, host) == 8);
    assert!(offset_of!(MirrorPlan, allocate) == 9);
    assert!(size_of::<Mirror>() == 16 && align_of::<Mirror>() == 8);
    assert!(offset_of!(Mirror, handle) == 0 && offset_of!(Mirror, va) == 4);
    assert!(offset_of!(Mirror, generation) == 8);
    assert!(size_of::<View>() == 136 && align_of::<View>() == 8);
    assert!(offset_of!(View, storage) == 0 && offset_of!(View, parent_offset) == 56);
    assert!(offset_of!(View, pixel) == 64 && offset_of!(View, depth) == 72);
    assert!(offset_of!(View, images) == 80 && offset_of!(View, alpha_pitch) == 88);
    assert!(offset_of!(View, alpha) == 96 && offset_of!(View, generation) == 104);
    assert!(offset_of!(View, root_handle) == 112 && offset_of!(View, swizzle) == 116);
    assert!(offset_of!(View, surface_id) == 120 && offset_of!(View, kind) == 124);
    assert!(offset_of!(View, parent) == 125 && offset_of!(View, imported) == 126);
    assert!(offset_of!(View, root_owned) == 127 && offset_of!(View, root_buffer) == 128);
    assert!(offset_of!(View, root_imported) == 129 && offset_of!(View, clean) == 130);
    assert!(offset_of!(View, window_server) == 131 && offset_of!(View, compute) == 132);
    assert!(offset_of!(View, mirrored) == 133);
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

// SAFETY: Unique native/sampling.h definition. All root fields are copied.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_color_chain(
    levels: usize,
    kind: u8,
    parent: bool,
    imported: bool,
    handle: u32,
) -> bool {
    crate::sampling::color_chain(levels, kind, parent, imported, handle)
}

// SAFETY: Unique native/sampling.h entry borrowing the immutable source
// snapshot for this call only. No native operations run under this borrow.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_mirror_plan(source: &MirrorSource, upload: bool) -> MirrorPlan {
    source.plan(upload)
}

/// # Safety
/// Lend one initialized, exclusive compiler slot and either a separate
/// immutable generation on the stack for sampling or NULL for upload.
// SAFETY: Sole native/sampling.h definition for binding the mirror.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_bind_mirror(
    image: &mut Binding,
    mirror: Mirror,
    current: Option<&u64>,
) -> bool {
    mirror.bind(image, current)
}

/// # Safety
/// Lend the zero-initialized compiler record with the native mapping filled
/// in. Keep the retained view and both immutable mip tables live and disjoint
/// from the record. No pixel address is dereferenced or retained.
// SAFETY: Sole native/sampling.h entry for both AIR binding paths.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_bind_texture(view: &View<'_>, image: &mut Binding) -> bool {
    view.bind(image)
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
