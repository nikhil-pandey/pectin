//! Value-only render-pass exports. The Objective-C encoder owns every texture.
#![allow(
    unsafe_code,
    reason = "native/attachment.h declares the Metal plug-in symbols"
)]

use crate::attachment::{
    self, Action, ActionError, AspectStore, Attachment, ColorStore, Image, ImageError, Pass,
};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<ImageError>() == 4 && size_of::<ActionError>() == 4);
    assert!(size_of::<Image>() == 16 && align_of::<Image>() == 8);
    assert!(offset_of!(Image, index) == 0 && offset_of!(Image, error) == 8);
    assert!(size_of::<Action>() == 12 && align_of::<Action>() == 4);
    assert!(offset_of!(Action, samples) == 0 && offset_of!(Action, store) == 4);
    assert!(offset_of!(Action, resolve) == 5 && offset_of!(Action, error) == 8);
    assert!(size_of::<ColorStore>() == 4 && align_of::<ColorStore>() == 1);
    assert!(offset_of!(ColorStore, change) == 0 && offset_of!(ColorStore, store) == 1);
    assert!(offset_of!(ColorStore, resolve) == 2 && offset_of!(ColorStore, shader_resolve) == 3);
    assert!(size_of::<AspectStore>() == 1);
    assert!(size_of::<Attachment>() == 20 && align_of::<Attachment>() == 4);
    assert!(offset_of!(Attachment, width) == 0 && offset_of!(Attachment, height) == 4);
    assert!(offset_of!(Attachment, samples) == 8 && offset_of!(Attachment, pixel_format) == 12);
    assert!(offset_of!(Attachment, slot) == 16 && offset_of!(Attachment, target) == 17);
    assert!(offset_of!(Attachment, resolve) == 18);
    assert!(size_of::<Pass>() == 16 && align_of::<Pass>() == 4);
    assert!(offset_of!(Pass, width) == 0 && offset_of!(Pass, height) == 4);
    assert!(offset_of!(Pass, samples) == 8 && offset_of!(Pass, mismatch) == 12);
    assert!(offset_of!(Pass, shader_bit) == 13 && offset_of!(Pass, resolve_bit) == 14);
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

// SAFETY: Unique native/attachment.h symbol. The encoder supplies a single eligible bit or zero.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_color_store(
    action: usize,
    bound: bool,
    samples: u32,
    shader_bit: u8,
    shader_resolve: u8,
) -> ColorStore {
    attachment::color_store(action, bound, samples, shader_bit, shader_resolve)
}

// SAFETY: Unique native/attachment.h symbol. The depth/stencil action enum is output only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_aspect_store(action: usize, bound: bool) -> AspectStore {
    attachment::aspect_store(action, bound)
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
extern "C" fn pectin_metal_pass_attachment(pass: Pass, attachment: Attachment) -> Pass {
    pass.include(attachment)
}
