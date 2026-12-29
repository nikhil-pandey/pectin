//! Native projections for graphics/compositor/stage.h.
#![allow(
    unsafe_code,
    reason = "unique C exports and active draw fields in stage.h"
)]

use crate::{drawing::Stages, stage};
use core::{ffi::c_void, mem::MaybeUninit};

#[repr(C)]
struct TextureFormat {
    format: i32,
    bpp: u32,
}

const _: () = {
    assert!(size_of::<TextureFormat>() == 8 && align_of::<TextureFormat>() == 4);
    assert!(core::mem::offset_of!(TextureFormat, format) == 0);
    assert!(core::mem::offset_of!(TextureFormat, bpp) == 4);
};

/// # Safety
/// Supply a live native draw, its blend field and exclusive output storage.
/// The callback must project an active texture from that draw synchronously.
/// Only a supported stage selection requires an initialized blend.
// SAFETY: Unique export matching the declaration in stage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_stages(
    fs: i32,
    op: i32,
    first: i32,
    second: i32,
    texfn: i32,
    taps: i32,
    symmetry: i32,
    draw: *const c_void,
    texture: unsafe extern "C" fn(*const c_void, u32) -> TextureFormat,
    blend: &MaybeUninit<i32>,
    output: &mut MaybeUninit<Stages>,
) -> bool {
    let Some(inputs) = stage::normalise(fs, op, [first, second], texfn, taps, symmetry) else {
        return false;
    };
    let Some(stages) = Stages::resolve(
        inputs,
        |slot| {
            // SAFETY: The stage selector requests only active slots 0 and 1.
            let source = unsafe { texture(draw, slot as u32) };
            (source.format, source.bpp)
        },
        // SAFETY: Normalisation succeeded, so blend is active and initialized.
        || unsafe { blend.assume_init() },
    ) else {
        return false;
    };
    output.write(stages);
    true
}

#[cfg(feature = "comparison")]
// SAFETY: Unique int-to-int export matching stage.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_v3d_factor(value: i32) -> i32 {
    stage::factor(value)
}

#[cfg(feature = "comparison")]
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
