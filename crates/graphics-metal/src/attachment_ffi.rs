//! Value-only render-pass exports. The Objective-C encoder owns every texture.
#![allow(
    unsafe_code,
    reason = "native/attachment.h declares the Metal plug-in symbols"
)]

use crate::attachment::{self, Action, ActionError, Image, ImageError, Pass};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<ImageError>() == 4 && size_of::<ActionError>() == 4);
    assert!(size_of::<Image>() == 16 && align_of::<Image>() == 8);
    assert!(offset_of!(Image, index) == 0 && offset_of!(Image, error) == 8);
    assert!(size_of::<Action>() == 12 && align_of::<Action>() == 4);
    assert!(offset_of!(Action, samples) == 0 && offset_of!(Action, store) == 4);
    assert!(offset_of!(Action, resolve) == 5 && offset_of!(Action, error) == 8);
    assert!(size_of::<Pass>() == 16 && align_of::<Pass>() == 4);
    assert!(offset_of!(Pass, width) == 0 && offset_of!(Pass, height) == 4);
    assert!(offset_of!(Pass, samples) == 8 && offset_of!(Pass, mismatch) == 12);
};

// SAFETY: Unique native/attachment.h symbol. Only image counts and indices cross the boundary.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_attachment_image(
    images: usize,
    volume: bool,
    level: usize,
    slice: usize,
    plane: usize,
    layers: usize,
) -> Image {
    attachment::image(images, volume, level, slice, plane, layers)
}

// SAFETY: Unique native/attachment.h symbol. The error enum is output only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_attachment_action(
    color: bool,
    multisample: bool,
    target: bool,
    store: usize,
) -> Action {
    attachment::action(color, multisample, target, store)
}

// SAFETY: Unique native/attachment.h symbol. Both pass records are copied by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_pass_attachment(
    pass: Pass,
    samples: u32,
    bound: bool,
    width: u32,
    height: u32,
) -> Pass {
    pass.include(samples, bound.then_some((width, height)))
}
