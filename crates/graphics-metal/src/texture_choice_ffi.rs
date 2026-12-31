//! Borrowed desktop textures from native/texture_choice.h.
#![allow(
    unsafe_code,
    reason = "Metal texture mappings and the native binding collector"
)]

use crate::desktop_ffi::{Bitmap, Coverage};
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
/// The owner supplies the format's byte width and stable mappings containing
/// the initialized samples. No borrow of row padding or skipped pixels is needed.
// SAFETY: Sole native/texture_choice.h definition. No storage escapes the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_sample_content(
    image: Bitmap,
    alpha: Coverage,
    bytes: usize,
) -> usize {
    if image.base.is_null() || image.pitch == 0 || !matches!(bytes, 1 | 2 | 4 | 8) {
        return 0;
    }
    let width = image.width.min(image.pitch / bytes);
    let height = image.height.min(image.length / image.pitch);
    if width == 0 || height == 0 {
        return 0;
    }
    choice::samples(width, height, image.format, bytes, |x, y| {
        let offset = y * image.pitch + x * bytes;
        // SAFETY: The clamped height includes only whole rows, and each
        // sampled pixel ends within the pitch. No alignment is assumed.
        let pixel = unsafe {
            let p = image.base.add(offset);
            match bytes {
                1 => u64::from(p.read()),
                2 => u64::from(p.cast::<u16>().read_unaligned()),
                4 => u64::from(p.cast::<u32>().read_unaligned()),
                _ => p.cast::<u64>().read_unaligned(),
            }
        };
        let mut mask = None;
        if matches!(image.format, 550 | 551)
            && !alpha.base.is_null()
            && width <= alpha.length
            && (y == 0 || alpha.pitch <= (alpha.length - width) / y)
        {
            // SAFETY: A complete coverage row fits, including column x.
            mask = Some(unsafe { alpha.base.add(y * alpha.pitch + x).read() });
        }
        (pixel, mask)
    })
}
