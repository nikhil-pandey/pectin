//! Compact application vertex streams and native color and depth allocations.
#![allow(
    unsafe_code,
    reason = "native/raster.h exports and borrowed buffer storage"
)]

use crate::raster::{self, Canvas, Lighting, Projected, Vertex};
use core::{
    mem::{MaybeUninit, offset_of},
    slice,
};

#[repr(C)]
struct Target {
    color: *mut u8,
    color_bytes: usize,
    depth: *mut f32,
    depth_bytes: usize,
    width: usize,
    height: usize,
    pitch: usize,
}

#[repr(C)]
struct Draw {
    vertices: *const u8,
    vertex_bytes: usize,
    lighting: *const u8,
    lighting_bytes: usize,
    first: usize,
    count: usize,
    cull: bool,
    has_lighting: bool,
    fresh_depth: bool,
}

const _: () = {
    assert!(size_of::<Vertex>() == 40 && align_of::<Vertex>() == 4);
    assert!(offset_of!(Vertex, position) == 0 && offset_of!(Vertex, normal) == 12);
    assert!(offset_of!(Vertex, rgba) == 24);
    assert!(size_of::<Lighting>() == 80 && align_of::<Lighting>() == 4);
    assert!(offset_of!(Lighting, mvp) == 0 && offset_of!(Lighting, direction) == 64);
    assert!(size_of::<Projected>() == 28 && align_of::<Projected>() == 4);
    assert!(offset_of!(Projected, x) == 0 && offset_of!(Projected, y) == 4);
    assert!(offset_of!(Projected, z) == 8 && offset_of!(Projected, bgr) == 12);
    assert!(offset_of!(Projected, alpha) == 24);
    assert!(size_of::<Target>() == 56 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, color) == 0 && offset_of!(Target, color_bytes) == 8);
    assert!(offset_of!(Target, depth) == 16 && offset_of!(Target, depth_bytes) == 24);
    assert!(offset_of!(Target, width) == 32 && offset_of!(Target, height) == 40);
    assert!(offset_of!(Target, pitch) == 48);
    assert!(size_of::<Draw>() == 56 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, vertices) == 0 && offset_of!(Draw, vertex_bytes) == 8);
    assert!(offset_of!(Draw, lighting) == 16 && offset_of!(Draw, lighting_bytes) == 24);
    assert!(offset_of!(Draw, first) == 32 && offset_of!(Draw, count) == 40);
    assert!(offset_of!(Draw, cull) == 48 && offset_of!(Draw, has_lighting) == 49);
    assert!(offset_of!(Draw, fresh_depth) == 50);
};

// SAFETY: Sole native/raster.h definition, using copied texture dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_raster_depth_bytes(width: usize, height: usize) -> usize {
    raster::depth_bytes(width, height).unwrap_or_default()
}

// SAFETY: Sole native/raster.h clear conversion, using copied components.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_raster_clear(r: f32, g: f32, b: f32, a: f32) -> u32 {
    raster::bgra([b, g, r], a)
}

/// # Safety
/// Supply the live allocations and byte lengths described by native/raster.h.
/// Only fresh depth may be uninitialized. The depth buffer must be aligned
/// and exclusive. The selected input records must be readable until copied.
// SAFETY: Sole native/raster.h draw entry. The encoder owns the mappings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_raster_draw(target: Target, draw: Draw) {
    if target.depth.is_null()
        || !target.depth.is_aligned()
        || target.depth_bytes > isize::MAX as usize
    {
        return;
    }
    let count = target.depth_bytes / size_of::<f32>();
    if draw.fresh_depth {
        // SAFETY: The texture owns this entire new allocation. Initialize it
        // even if a later input check rejects the first draw.
        let fresh =
            unsafe { slice::from_raw_parts_mut(target.depth.cast::<MaybeUninit<f32>>(), count) };
        fresh.fill(MaybeUninit::new(1.0e9));
    }
    let canvas = Canvas {
        width: target.width,
        height: target.height,
        pitch: target.pitch,
    };
    if target.color.is_null() || !canvas.fits(target.color_bytes, target.depth_bytes) {
        return;
    }
    let vertices = draw.vertex_bytes.min(isize::MAX as usize) / size_of::<Vertex>();
    let triangles = draw.count / 3;
    if draw.vertices.is_null() || draw.first > vertices || triangles > (vertices - draw.first) / 3 {
        return;
    }
    if draw.has_lighting && (draw.lighting.is_null() || draw.lighting_bytes < size_of::<Lighting>())
    {
        return;
    }
    // SAFETY: The separate depth allocation was initialized here or on a previous draw.
    let depth = unsafe { slice::from_raw_parts_mut(target.depth, count) };
    for triangle in 0..triangles {
        let first = draw.first + 3 * triangle;
        // SAFETY: Three compact records fit at this vertex index. Buffer
        // offsets need not have float alignment.
        let points = unsafe {
            draw.vertices
                .cast::<Vertex>()
                .add(first)
                .cast::<[Vertex; 3]>()
                .read_unaligned()
        };
        let lighting = if draw.has_lighting {
            // SAFETY: The complete lighting block fits the selected binding.
            unsafe { draw.lighting.cast::<Lighting>().read_unaligned() }
        } else {
            Lighting::IDENTITY
        };
        canvas.triangle(points, &lighting, draw.cull, depth, |index, color| {
            // SAFETY: The canvas check bounds even the last visible word.
            // Write only covered pixels, leaving row padding untouched.
            unsafe { target.color.cast::<u32>().add(index).write_unaligned(color) }
        });
    }
}

/// # Safety
/// The comparison fixture supplies aligned initialized inputs and a
/// separate aligned, writable projection record.
// SAFETY: Sole PECTIN_METAL_PIXEL_COMPARISON entry for direct projection.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_raster_project(
    out: &mut MaybeUninit<Projected>,
    vertex: &Vertex,
    light: &Lighting,
    width: i32,
    height: i32,
) -> bool {
    let Some(point) = vertex.project(light, width, height) else {
        return false;
    };
    out.write(point);
    true
}
