//! Borrow only the active fields of each QuartzCore fragment binding.
#![allow(unsafe_code, reason = "unaligned uniform fields in native/blur.h")]

use crate::blur::{self, Blur, Glass, Layout};
use crate::math_ffi::finite;
use crate::vertex::half;
use core::mem::offset_of;
use core::slice;

const _: () = {
    assert!(size_of::<Blur>() == 12 && align_of::<Blur>() == 4);
    assert!(offset_of!(Blur, taps) == 0 && offset_of!(Blur, symmetry) == 4);
    assert!(offset_of!(Blur, divide_alpha) == 8 && offset_of!(Blur, valid) == 9);
    assert!(size_of::<Glass>() == 12 && align_of::<Glass>() == 4);
    assert!(offset_of!(Glass, opacity) == 0 && offset_of!(Glass, complement) == 4);
    assert!(offset_of!(Glass, valid) == 8);
};

// SAFETY: Sole native/blur.h definition. Both inputs are scalar values.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_blur_bytes(kind: i32, variable: bool) -> usize {
    if variable {
        52
    } else {
        Layout::new(kind).bytes()
    }
}

/// # Safety
/// Supply 13 initialized floats and a separate zeroed raster array.
// SAFETY: Sole native/blur.h definition. No pointer escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_variable_blur(base: *const u8, raster: &mut [f32; 14]) -> bool {
    // SAFETY: Native admission checked the 52-byte variable blur binding.
    let values = unsafe { base.cast::<[f32; 13]>().read_unaligned() };
    raster[..13].copy_from_slice(&values);
    values.into_iter().all(finite)
}

/// # Safety
/// The admitted binding covers the initialized offsets and weights for
/// this kind in native/blur.h. Lend two separate zeroed raster arrays.
// SAFETY: Sole native/blur.h definition. No pointer escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_blur(
    kind: i32,
    base: *const u8,
    offsets: &mut [f32; 16],
    weights: &mut [f32; 8],
) -> Blur {
    let layout = Layout::new(kind);
    // SAFETY: The active prefix has at most six float2 pairs. Weight
    // storage starts at 64. Stop before every unused byte of both arrays.
    let pairs = unsafe { slice::from_raw_parts(base, layout.offsets * 8) };
    // SAFETY: The selected zero to seven halves fit the 80-byte binding.
    let bytes = unsafe { slice::from_raw_parts(base.add(64), layout.weights * 2) };
    let divide = if layout.narrow() {
        // SAFETY: Only NarrowBlurUniforms requires a complete word at 80.
        unsafe { base.add(80).cast::<u16>().read_unaligned() }
    } else {
        0
    };
    layout.decode(pairs, bytes, divide, offsets, weights)
}

/// # Safety
/// A non-null binding with at least two bytes supplies one initialized half.
// SAFETY: Sole native/blur.h definition. No pointer escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_blur_edr(base: *const u8, bytes: usize) -> f32 {
    if base.is_null() || bytes < 2 {
        return 1.0;
    }
    // SAFETY: The first complete half is the exposure.
    let word = unsafe { base.cast::<u16>().read_unaligned() };
    blur::scale(half(word, false), 1.0)
}

/// # Safety
/// Lend the active fields of both optional bindings and a disjoint
/// zeroed matrix as specified in native/blur.h. Inputs may alias.
// SAFETY: Sole native/blur.h definition. No pointer escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_glass(
    base: *const u8,
    bytes: usize,
    extension: *const u8,
    extension_bytes: usize,
    matrix: &mut [f32; 12],
) -> Glass {
    let mut glass = Glass::default();
    if !base.is_null() && bytes >= 184 {
        // SAFETY: Both fields fit this binding. Leave intervening bytes alone.
        let words = unsafe { base.add(80).cast::<[u16; 12]>().read_unaligned() };
        // SAFETY: Opacity occupies the last two required bytes.
        let opacity = unsafe { base.add(182).cast::<u16>().read_unaligned() };
        glass = blur::glass(words, opacity, matrix);
    }
    // The extension remains active even when the face is absent or invalid.
    if !extension.is_null() && extension_bytes >= 20 {
        // SAFETY: A complete max_luma_complement fits the extension.
        let value = unsafe { extension.add(16).cast::<f32>().read_unaligned() };
        glass.complement = blur::scale(value, 0.0);
    }
    glass
}
