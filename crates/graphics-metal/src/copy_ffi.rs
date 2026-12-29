//! The encoder supplies disjoint rectangle metadata and native vertex storage.
#![allow(
    unsafe_code,
    reason = "native/copy.h exports and borrowed encoder arrays"
)]

use crate::copy::{Action, Blit, BlitPlan, Draw, MAX_RECTS, Quad, Surfaces, Vertices};
use core::{
    mem::{MaybeUninit, offset_of},
    slice,
};

const _: () = {
    assert!(size_of::<Blit>() == 96 && align_of::<Blit>() == 8);
    assert!(offset_of!(Blit, source_size) == 0 && offset_of!(Blit, target_size) == 16);
    assert!(offset_of!(Blit, source_origin) == 32 && offset_of!(Blit, target_origin) == 48);
    assert!(offset_of!(Blit, extent) == 64 && offset_of!(Blit, source_pixel) == 80);
    assert!(offset_of!(Blit, target_pixel) == 88);
    assert!(size_of::<Action>() == 4 && size_of::<Quad>() == 56 && align_of::<Quad>() == 4);
    assert!(offset_of!(Quad, area) == 0 && offset_of!(Quad, uv) == 16);
    assert!(offset_of!(Quad, clamp) == 32 && offset_of!(Quad, edge) == 48);
    assert!(offset_of!(Quad, blend) == 52);
    assert!(size_of::<BlitPlan>() == 60 && align_of::<BlitPlan>() == 4);
    assert!(offset_of!(BlitPlan, action) == 0 && offset_of!(BlitPlan, quad) == 4);
    assert!(size_of::<Surfaces>() == 12 && align_of::<Surfaces>() == 4);
    assert!(offset_of!(Surfaces, source) == 0 && offset_of!(Surfaces, target) == 4);
    assert!(offset_of!(Surfaces, tint) == 8);
    assert!(size_of::<Draw>() == 52 && align_of::<Draw>() == 4);
    assert!(offset_of!(Draw, clip) == 0 && offset_of!(Draw, clamp) == 16);
    assert!(offset_of!(Draw, format) == 32 && offset_of!(Draw, edge) == 36);
    assert!(offset_of!(Draw, blend) == 40 && offset_of!(Draw, count) == 44);
    assert!(offset_of!(Draw, colors) == 48);
    assert!(size_of::<Vertices>() == 240 && align_of::<Vertices>() == 4);
};

// SAFETY: Unique native/copy.h mapping. The request contains copied fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_copy_blit(blit: Blit) -> BlitPlan {
    blit.plan()
}

/// # Safety
/// Lend exclusive aligned storage for six consecutive mfws_vertex records.
// SAFETY: Unique native/copy.h definition. Write the full output before return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_copy_quad(
    surfaces: Surfaces,
    quad: Quad,
    vertices: &mut MaybeUninit<Vertices>,
) -> Draw {
    let (draw, data) = surfaces.quad(quad);
    vertices.write(data);
    draw
}

/// # Safety
/// Supply 1 to RV_SD_MAX_RECTS initialized rectangles. Lend separate exclusive
/// storage for six mfws_vertex records per rectangle. Both arrays must be
/// aligned and live through the call.
// SAFETY: Unique native/copy.h definition. Neither array escapes this call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_copy_rects(
    surfaces: Surfaces,
    width: usize,
    height: usize,
    rects: *const [i32; 4],
    count: usize,
    vertices: *mut MaybeUninit<Vertices>,
) -> Draw {
    assert!((1..=MAX_RECTS).contains(&count));
    // SAFETY: The caller bounds both arrays by the same nonzero count.
    let rects = unsafe { slice::from_raw_parts(rects, count) };
    // SAFETY: Only the initialized prefix of the fresh output escapes to C.
    let vertices = unsafe { slice::from_raw_parts_mut(vertices, count) };
    surfaces.damage([width, height], rects, |index, data| {
        vertices[index].write(data);
    })
}
