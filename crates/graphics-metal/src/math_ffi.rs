//! Floating-point operations shared by the sampling and kernel encoders.
#![allow(unsafe_code, reason = "libSystem log2f and ARM64 FP contraction")]

// The encoder uses stricter bounds than IEEE isFinite.
pub(crate) fn finite(x: f32) -> bool {
    x > -3.0e38 && x < 3.0e38
}

// SAFETY: Clang lowers the encoder's __builtin_log2f to this libSystem
// function. It accepts a scalar float and has no pointer preconditions.
unsafe extern "C" {
    pub(crate) safe fn log2f(value: f32) -> f32;
}

// Clang contracts these expressions on ARM64 only. Keep the rounding of
// the original sampling phase, blur coordinates and texture gradients on each architecture.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) fn phase_error(base: f64, slope: f64, position: f64) -> f64 {
    use core::arch::aarch64::{vdup_n_f64, vfma_f64, vget_lane_f64};
    // SAFETY: The target guarantees NEON and lane zero is in bounds.
    unsafe {
        let value = vfma_f64(vdup_n_f64(base), vdup_n_f64(slope), vdup_n_f64(position));
        vget_lane_f64::<0>(value)
    }
}

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) fn affine(base: f32, a: f32, b: f32) -> f32 {
    use core::arch::aarch64::{vdup_n_f32, vfma_f32, vget_lane_f32};
    // SAFETY: The target guarantees NEON and both lanes hold identical inputs.
    unsafe {
        let value = vfma_f32(vdup_n_f32(base), vdup_n_f32(a), vdup_n_f32(b));
        vget_lane_f32::<0>(value)
    }
}

#[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
pub(crate) fn phase_error(base: f64, slope: f64, position: f64) -> f64 {
    base + slope * position
}

#[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
pub(crate) fn affine(base: f32, a: f32, b: f32) -> f32 {
    base + a * b
}
