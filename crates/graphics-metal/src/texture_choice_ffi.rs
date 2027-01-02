//! Borrowed desktop textures from native/texture_choice.h.
#![allow(
    unsafe_code,
    reason = "Metal texture mappings and the native binding collector"
)]

use crate::bitmap::{Bitmap, Coverage};
use crate::texture::choice::{self, Choice};
use core::ffi::c_void;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Choice>() == 40 && align_of::<Choice>() == 8);
    assert!(offset_of!(Choice, chosen) == 0 && offset_of!(Choice, empty) == 8);
    assert!(offset_of!(Choice, samples) == 16 && offset_of!(Choice, score) == 24);
    assert!(offset_of!(Choice, label) == 32);
};

// SAFETY: The only native/texture_choice.h definition. No pointers cross this call.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_layer_candidate(
    kind: u32,
    width: usize,
    height: usize,
    format: usize,
    surface: bool,
) -> bool {
    choice::candidate(kind, width, height, format, surface)
}

/// # Safety
/// Lend the initialized binding record exclusively during the call. The native
/// owner keeps every texture in the record alive until selection is complete.
// SAFETY: Sole native/texture_choice.h definition. Tokens are opaque.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_consider(
    best: &mut Choice,
    kind: u32,
    token: *mut c_void,
    samples: usize,
    area: u64,
    surface: bool,
) -> bool {
    best.consider(kind, token, samples, area, surface)
}

/// # Safety
/// The owner supplies stable mappings containing initialized samples.
// SAFETY: Sole native/texture_choice.h definition. No storage escapes the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_sample_texture(image: Bitmap, alpha: Coverage) -> usize {
    // SAFETY: The native caller supplies both live mappings through return.
    unsafe { sample_texture(image, alpha) }
}

/// # Safety
/// The image and coverage mappings must contain the initialized samples
/// described by their lengths and stay readable through the last load.
pub(crate) unsafe fn sample_texture(mut image: Bitmap, alpha: Coverage) -> usize {
    if !image.bounds() {
        return 0;
    }
    let pixel = crate::pixels::Pixel::new(image.format);
    choice::samples(image.width, image.height, |x, y| {
        // SAFETY: Complete source rows and columns are bounded above.
        // The coverage reader checks for the full row before using it.
        unsafe { crate::bitmap_ffi::read(image, pixel, alpha, image.width, x, y) }
    })
}
