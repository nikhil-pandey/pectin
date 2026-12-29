//! Copied display colors and borrowed output arrays for mfws.h.
#![allow(
    unsafe_code,
    reason = "mfws.h exports and the existing ARM64 multiply-add contract"
)]

use crate::color::display::{self, PARAMS, Tint};
use core::mem::{MaybeUninit, offset_of};

const _: () = {
    assert!(size_of::<Tint>() == 44 && align_of::<Tint>() == 4);
    assert!(offset_of!(Tint, matrix) == 0 && offset_of!(Tint, contrast) == 36);
    assert!(offset_of!(Tint, inverted) == 40 && PARAMS == 168);
};

/// # Safety
/// Lend ten initialized words of the direct scanout reply, without mutation
/// for the duration of the call.
// SAFETY: Unique definition matching the native tint adapter in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_tint(words: &[u64; 10]) -> Tint {
    Tint::read(words)
}

/// # Safety
/// Lend an optional initialized tint and a separate exclusive output array
/// of MFWS_CPROG_FLOATS floats through the call.
// SAFETY: Unique definition matching the display program adapter in mfws.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ws_display_colors(
    white: f32,
    tint: Option<&Tint>,
    params: &mut MaybeUninit<[f32; PARAMS]>,
) -> u32 {
    display::colors(white, tint, params.write([0.0; PARAMS]))
}

/// # Safety
/// Lend exclusive aligned output storage for the twelve matrix floats.
// SAFETY: Unique definition matching mfws.h. No previous values are read.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfws_ycc_matrix(
    matrix: &mut MaybeUninit<[f32; 12]>,
    raw: i32,
    kr: f64,
    kb: f64,
    full: i32,
) {
    matrix.write(display::ycc(raw != 0, kr, kb, full != 0));
}

// The ARM64 Metal build contracts each offset into one FMADD. Core's
// scalar floats lack mul_add in no_std. Use the same single rounding on
// that target and retain separate operations for the Intel slice.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) fn row_offset(base: f64, coefficient: f64, offset: f64) -> f64 {
    use core::arch::aarch64::{vdup_n_f64, vfma_f64, vget_lane_f64};
    // SAFETY: The build target guarantees NEON and lane zero is in bounds.
    unsafe {
        let value = vfma_f64(
            vdup_n_f64(base),
            vdup_n_f64(coefficient),
            vdup_n_f64(offset),
        );
        vget_lane_f64::<0>(value)
    }
}

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) fn tone_offset(scale: f32) -> f32 {
    use core::arch::aarch64::{vdup_n_f32, vfma_f32, vget_lane_f32};
    // SAFETY: The build target guarantees NEON. Both lanes hold the same
    // inputs and only lane zero is returned.
    unsafe {
        let value = vfma_f32(vdup_n_f32(0.5), vdup_n_f32(scale), vdup_n_f32(-0.5));
        vget_lane_f32::<0>(value)
    }
}

#[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
pub(crate) fn row_offset(base: f64, coefficient: f64, offset: f64) -> f64 {
    base + coefficient * offset
}

#[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
pub(crate) fn tone_offset(scale: f32) -> f32 {
    0.5 - 0.5 * scale
}
