//! Single-record entries used only by tests/graphics/test_geometry.c.
use super::{Buffer, Geometry, Pulled};
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Pulled>() == 52 && align_of::<Pulled>() == 4);
    assert!(offset_of!(Pulled, position) == 0 && offset_of!(Pulled, texture0) == 16);
    assert!(offset_of!(Pulled, texture1) == 24 && offset_of!(Pulled, color) == 32);
    assert!(offset_of!(Pulled, valid) == 48);
};

/// # Safety
/// Supply initialized coordinates and color in each complete record.
// SAFETY: Unique native/encoder.h fixture entry borrowing one field set.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_vertex(
    layout: Geometry,
    base: *const u8,
    length: usize,
    index: usize,
) -> Pulled {
    // SAFETY: The fixture owns the borrowed fields for this call.
    unsafe { Buffer { base, length }.pull(&layout, index) }
}

/// # Safety
/// Supply the initialized diameter of a complete point.
// SAFETY: Unique native/encoder.h fixture entry borrowing one diameter.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_point_size(
    layout: Geometry,
    base: *const u8,
    length: usize,
    index: usize,
) -> f32 {
    // SAFETY: The fixture owns the borrowed field for this call.
    unsafe { Buffer { base, length }.diameter(&layout, index) }
}
