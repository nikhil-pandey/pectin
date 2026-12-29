//! Copied WindowServer surface fields. The Objective-C adapter owns all
//! imports, texture references and publication of the returned offsets.
#![allow(
    unsafe_code,
    reason = "native/surface.h exports and layout discriminant"
)]

use crate::surface::{self, Admission, Binding, Image, Kind, Layout, Storage};
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Kind>() == 1);
    assert!(size_of::<Admission>() == 8 && align_of::<Admission>() == 4);
    assert!(offset_of!(Admission, reason) == 0 && offset_of!(Admission, detail) == 4);
    assert!(size_of::<Image>() == 80 && align_of::<Image>() == 8);
    assert!(offset_of!(Image, pixel) == 0 && offset_of!(Image, width) == 8);
    assert!(offset_of!(Image, height) == 16 && offset_of!(Image, pitch) == 24);
    assert!(offset_of!(Image, length) == 32 && offset_of!(Image, chroma_width) == 40);
    assert!(offset_of!(Image, chroma_height) == 48 && offset_of!(Image, second_pitch) == 56);
    assert!(offset_of!(Image, second_length) == 64 && offset_of!(Image, second) == 72);
    assert!(offset_of!(Image, ordered) == 73 && offset_of!(Image, target) == 74);
    assert!(offset_of!(Image, parent) == 75);
    assert!(size_of::<Layout>() == 40 && align_of::<Layout>() == 8);
    assert!(offset_of!(Layout, bytes) == 0 && offset_of!(Layout, second_bytes) == 8);
    assert!(offset_of!(Layout, stage_length) == 16 && offset_of!(Layout, format) == 20);
    assert!(offset_of!(Layout, bpp) == 24 && offset_of!(Layout, why) == 28);
    assert!(offset_of!(Layout, query) == 32 && offset_of!(Layout, matrix) == 33);
    assert!(offset_of!(Layout, chroma) == 34 && offset_of!(Layout, second) == 35);
    assert!(offset_of!(Layout, target) == 36);
    assert!(size_of::<Storage>() == 64 && align_of::<Storage>() == 8);
    assert!(offset_of!(Storage, offset) == 0 && offset_of!(Storage, length) == 8);
    assert!(offset_of!(Storage, base) == 16 && offset_of!(Storage, first) == 24);
    assert!(offset_of!(Storage, second) == 32 && offset_of!(Storage, allocation) == 40);
    assert!(offset_of!(Storage, root_length) == 48 && offset_of!(Storage, handle) == 56);
    assert!(offset_of!(Storage, address) == 60);
    assert!(size_of::<Binding>() == 16 && align_of::<Binding>() == 4);
    assert!(offset_of!(Binding, offset) == 0 && offset_of!(Binding, length) == 4);
    assert!(offset_of!(Binding, second_offset) == 8 && offset_of!(Binding, why) == 12);
    assert!(offset_of!(Binding, kind) == 13);
};

// SAFETY: Sole native/surface.h entry for copied format and alias checks.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_surface_admit(
    pixel: usize,
    target: bool,
    present: bool,
    second: bool,
    alias: bool,
) -> Admission {
    surface::admit(pixel, target, present, second, alias)
}

// SAFETY: Sole native/surface.h entry for copied dimensions and flags.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_surface_layout(image: Image) -> Layout {
    image.layout()
}

/// # Safety
/// Return an unmodified successful layout so the query is a valid Kind.
// SAFETY: Sole native/surface.h entry. The integer addresses are only
// compared and subtracted, never converted to pointers by Rust.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_surface_bind(layout: Layout, storage: Storage) -> Binding {
    layout.bind(&storage)
}
