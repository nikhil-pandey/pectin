//! WindowServer kernel metadata and unaligned reads of active uniform fields.
//! The encoder owns both bindings and keeps their storage through this call.
#![allow(
    unsafe_code,
    reason = "native/kernel.h, unaligned uniform fields and ARM64 FP contraction"
)]

use crate::copy::Vertices;
use crate::kernel::{
    Blur, Capture, Kernel, Kind, Plan, Taps, Textures,
    backdrop::{self, Backdrop},
};
use core::ptr::read_unaligned;
use core::{
    ffi::{CStr, c_char},
    mem::{MaybeUninit, offset_of},
};

const _: () = {
    assert!(size_of::<Kind>() == 4 && size_of::<Kernel>() == 12 && align_of::<Kernel>() == 4);
    assert!(offset_of!(Kernel, kind) == 0 && offset_of!(Kernel, mode) == 4);
    assert!(offset_of!(Kernel, blend) == 8);
    assert!(size_of::<Textures>() == 104 && align_of::<Textures>() == 8);
    assert!(offset_of!(Textures, source_size) == 0 && offset_of!(Textures, target_size) == 16);
    assert!(offset_of!(Textures, source_pixel) == 32 && offset_of!(Textures, target_pixel) == 40);
    assert!(offset_of!(Textures, grid) == 48 && offset_of!(Textures, group) == 72);
    assert!(offset_of!(Textures, locked) == 96 && offset_of!(Textures, tint) == 97);
    assert!(size_of::<Plan>() == 120 && align_of::<Plan>() == 4);
    assert!(offset_of!(Plan, draw) == 0 && offset_of!(Plan, operation) == 52);
    assert!(offset_of!(Plan, mode) == 56 && offset_of!(Plan, divide_alpha) == 60);
    assert!(offset_of!(Plan, exposure) == 64 && offset_of!(Plan, offsets) == 68);
    assert!(offset_of!(Plan, weights) == 100 && offset_of!(Plan, empty) == 116);
    assert!(offset_of!(Plan, needs_clean) == 117);
};

/// # Safety
/// Lend the live NUL-terminated UTF-8 bytes returned by the pipeline name.
// SAFETY: Unique synchronous native/kernel.h entry. No bytes are retained.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_kernel(name: *const c_char) -> Kernel {
    // SAFETY: The selector supplied a non-null pointer to a terminated name.
    Kernel::classify(unsafe { CStr::from_ptr(name) }.to_bytes())
}

/// # Safety
/// Pass an unmodified kernel, live uniform buffers of the advertised lengths
/// (or null) and initialized fields for that binding per native/kernel.h.
/// Lend six disjoint writable vertices. Inputs need no particular alignment.
// SAFETY: Unique definition of the native/kernel.h planning entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_kernel_plan(
    kernel: Kernel,
    textures: Textures,
    u: *const u8,
    len: usize,
    u9: *const u8,
    len9: usize,
    vertices: &mut MaybeUninit<Vertices>,
) -> Plan {
    let len = if u.is_null() { 0 } else { len };
    let len9 = if u9.is_null() { 0 } else { len9 };
    let Some(surfaces) = kernel.bind(&textures, len, len9) else {
        return Plan::default();
    };
    let result = match kernel.kind {
        Kind::Capture | Kind::Downsample => {
            // SAFETY: The 64-byte binding supplies 0..8, 16..32 and 48..64
            // for both kernels. Padding and inactive fields are skipped.
            let capture = unsafe {
                Capture {
                    offset: read_unaligned(u.cast()),
                    transform: read_unaligned(u.add(16).cast()),
                    limits: read_unaligned(u.add(48).cast()),
                }
            };
            if kernel.kind == Kind::Capture {
                // SAFETY: Ordinary capture additionally supplies the four clamp words.
                let clamp = unsafe { read_unaligned(u.add(32).cast()) };
                capture.copy(surfaces, textures.target_size, clamp, kernel.blend)
            } else {
                capture.downsample(surfaces, &textures, || {
                    if len9 < 52 {
                        return None;
                    }
                    // SAFETY: The optional 52-byte block contains all 13 words.
                    Some(unsafe {
                        Taps {
                            offsets: read_unaligned(u9.cast()),
                            weights: read_unaligned(u9.add(32).cast()),
                            mode: read_unaligned(u9.add(48).cast()),
                        }
                    })
                })
            }
        }
        Kind::Hdr => {
            // SAFETY: bind checked 52 bytes at slot 9. Query mode before
            // comparing the exact bit patterns of the twelve quarter taps.
            let mode = unsafe { read_unaligned(u9.add(48).cast()) };
            if !backdrop::taps(mode, || {
                // SAFETY: This mode supplies the first 48 bytes.
                unsafe { read_unaligned(u9.cast()) }
            }) {
                return Plan::default();
            }
            // SAFETY: The matched 84-byte binding supplies 0..32 and 48..84.
            let capture = unsafe {
                Backdrop {
                    offset: read_unaligned(u.cast()),
                    count: read_unaligned(u.add(8).cast()),
                    zero: read_unaligned(u.add(12).cast()),
                    transform: read_unaligned(u.add(16).cast()),
                    bounds: read_unaligned(u.add(48).cast()),
                    interior: read_unaligned(u.add(64).cast()),
                    edge: read_unaligned(u.add(80).cast()),
                }
            };
            capture.plan(surfaces, &textures)
        }
        Kind::Blur => {
            // SAFETY: The 184-byte binding supplies the listed active fields.
            // The encoder copies the opaque tap bytes 0..96 separately.
            let blur = unsafe {
                Blur {
                    rect: read_unaligned(u.add(96).cast()),
                    settings: read_unaligned(u.add(116).cast()),
                    scale: read_unaligned(u.add(120).cast()),
                    bias: read_unaligned(u.add(128).cast()),
                    transform: read_unaligned(u.add(144).cast()),
                    size: read_unaligned(u.add(160).cast()),
                    outside: u.add(176).read(),
                    blend: read_unaligned(u.add(180).cast()),
                }
            };
            Some(blur.plan(&kernel, surfaces, textures.target_size))
        }
        Kind::NativeOnly | Kind::Clear | Kind::Unknown => None,
    };
    let Some((plan, data)) = result else {
        return Plan::default();
    };
    if !plan.empty {
        vertices.write(data);
    }
    plan
}

// Clang contracts these expressions on ARM64 only. Keep the rounding of
// the original sampling phase and blur coordinates on each architecture.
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
