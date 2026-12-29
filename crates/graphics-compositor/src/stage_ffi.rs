//! Native projections for graphics/compositor/stage.h.
#![allow(
    unsafe_code,
    reason = "unique C exports and active draw fields in stage.h"
)]

use crate::{drawing::Stages, stage};
use core::ffi::c_void;
use core::mem::offset_of;

#[repr(C)]
pub(crate) struct TextureFormat {
    format: i32,
    bpp: u32,
}

const _: () = {
    assert!(size_of::<TextureFormat>() == 8 && align_of::<TextureFormat>() == 4);
    assert!(core::mem::offset_of!(TextureFormat, format) == 0);
    assert!(core::mem::offset_of!(TextureFormat, bpp) == 4);
};

#[repr(C)]
pub(crate) struct Fields {
    fs: i32,
    op: i32,
    inputs: [i32; 2],
    texfn: i32,
    taps: i32,
    symmetry: i32,
    blend: *const i32,
}

pub(crate) type Texture = unsafe extern "C" fn(*const c_void, u32) -> TextureFormat;

const _: () = {
    assert!(size_of::<Fields>() == 40 && align_of::<Fields>() == 8);
    assert!(offset_of!(Fields, fs) == 0 && offset_of!(Fields, op) == 4);
    assert!(offset_of!(Fields, inputs) == 8 && offset_of!(Fields, texfn) == 16);
    assert!(offset_of!(Fields, taps) == 20 && offset_of!(Fields, symmetry) == 24);
    assert!(offset_of!(Fields, blend) == 32);
};

impl Fields {
    /// # Safety
    /// Supply the live draw that provided these fields. The texture callback
    /// projects one active slot. Supported inputs require an initialized blend.
    pub(crate) unsafe fn resolve(self, draw: *const c_void, texture: Texture) -> Option<Stages> {
        let inputs = stage::normalise(
            self.fs,
            self.op,
            self.inputs,
            self.texfn,
            self.taps,
            self.symmetry,
        )?;
        Stages::resolve(
            inputs,
            |slot| {
                // SAFETY: The stage selector requests only active slots 0 and 1.
                let source = unsafe { texture(draw, slot as u32) };
                (source.format, source.bpp)
            },
            // SAFETY: Normalisation succeeded, so blend is active and initialized.
            || unsafe { *self.blend },
        )
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the same draw and fields as resolve, with disjoint output storage.
// SAFETY: Unique export matching the declaration in stage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_stages(
    fields: Fields,
    draw: *const c_void,
    texture: Texture,
    output: &mut core::mem::MaybeUninit<Stages>,
) -> bool {
    // SAFETY: The comparison supplies the active fields from this draw.
    let Some(stages) = (unsafe { fields.resolve(draw, texture) }) else {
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

#[cfg(feature = "comparison")]
// SAFETY: Unique stage.h export. All arguments and the result are value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_raster_plan(draw: stage::Draw, triangle_limit: u32) -> stage::Raster {
    draw.raster(triangle_limit)
}
