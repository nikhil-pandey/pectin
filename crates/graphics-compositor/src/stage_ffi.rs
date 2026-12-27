//! Value-only exports for graphics/compositor/stage.h.
#![allow(unsafe_code, reason = "unique C export names for stage.h")]

use crate::stage::{self, Stages};

// SAFETY: The unique C definition returns four consecutive signed 32-bit fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_stages(
    fs: i32,
    op: i32,
    first: i32,
    second: i32,
    texfn: i32,
    taps: i32,
    symmetry: i32,
) -> Stages {
    stage::normalise(fs, op, [first, second], texfn, taps, symmetry).unwrap_or(Stages::INVALID)
}

// SAFETY: Unique int-to-int export matching stage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_v3d_factor(value: i32) -> i32 {
    stage::factor(value)
}

// SAFETY: Unique int-to-int export matching stage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_v3d_mode(value: i32) -> i32 {
    stage::mode(value)
}

#[repr(C)]
struct BlendState {
    bytes: [u8; 6],
}

const _: () = {
    assert!(size_of::<BlendState>() == 6 && align_of::<BlendState>() == 1);
    assert!(core::mem::offset_of!(BlendState, bytes) == 0);
};

// SAFETY: Unique stage.h export. All arguments and the result are value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_raster_plan(
    format: i32,
    blend: i32,
    state: BlendState,
    mask: u8,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    width: u32,
    height: u32,
    vertices: u32,
    strip: bool,
    triangle_limit: u32,
) -> stage::Raster {
    stage::Draw {
        format,
        blend,
        state: state.bytes,
        mask,
        clip: crate::geometry::Rect { x0, y0, x1, y1 },
        target: [width, height],
        vertices,
        strip,
    }
    .raster(triangle_limit)
}
