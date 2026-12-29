//! Borrow only the selected fields of native vertex buffers during a pull.
#![allow(unsafe_code, reason = "native/encoder.h vertex storage and exports")]

use crate::encoder::Geometry;
use crate::vertex::{self, Pulled, Sources};
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Sources>() == 5 && align_of::<Sources>() == 1);
    assert!(offset_of!(Sources, position) == 0 && offset_of!(Sources, texture0) == 1);
    assert!(offset_of!(Sources, texture1) == 2 && offset_of!(Sources, color) == 3);
    assert!(offset_of!(Sources, transform) == 4);
    assert!(size_of::<Pulled>() == 52 && align_of::<Pulled>() == 4);
    assert!(offset_of!(Pulled, position) == 0 && offset_of!(Pulled, texture0) == 16);
    assert!(offset_of!(Pulled, texture1) == 24 && offset_of!(Pulled, color) == 32);
    assert!(offset_of!(Pulled, valid) == 48);
};

/// # Safety
/// Both arrays must be readable, initialized and immutable for this call.
// SAFETY: Unique native/encoder.h symbol. The encoder owns both pipeline arrays.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_vertex_sources(
    shader: i32,
    formats: &[u8; 8],
    buffers: &[u8; 8],
) -> Sources {
    vertex::sources(shader, formats, buffers)
}

/// # Safety
/// For a complete supported field, supply that many initialized, immutable
/// bytes at base. The four output floats must be aligned and writable.
// SAFETY: Unique native/encoder.h symbol. No unaligned input pointer escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_attribute(
    base: *const u8,
    available: usize,
    format: usize,
    out: *mut [f32; 4],
) -> bool {
    let field = vertex::width(format).filter(|&width| !base.is_null() && width <= available);
    let bytes = field.map_or(&[][..], |width| {
        // SAFETY: The format selects at most 16 initialized bytes within the
        // remaining buffer. u8 needs no alignment.
        unsafe { core::slice::from_raw_parts(base, width) }
    });
    let values = vertex::attribute(format, bytes);
    // SAFETY: The encoder supplies four exclusive floats even on failure.
    unsafe { out.write(values) };
    field.is_some()
}

/// # Safety
/// For a complete record at index, base must cover the coordinate and color
/// fields in a single allocation. Only those fields must be initialized
/// and readable, with no writes until this call returns.
// SAFETY: Unique native/encoder.h symbol. Only copied values are returned.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_vertex(
    layout: Geometry,
    base: *const u8,
    bytes: usize,
    index: usize,
) -> Pulled {
    let Some((coordinates, color)) = layout.fields(bytes, index) else {
        return Pulled::default();
    };
    if base.is_null() {
        return Pulled::default();
    }
    // SAFETY: fields checked both ranges against this record and excluded
    // any padding. Neither slice outlives the encoder's immutable borrow.
    unsafe {
        layout.pull(
            core::slice::from_raw_parts(base.add(coordinates.start), coordinates.len()),
            core::slice::from_raw_parts(base.add(color.start), color.len()),
        )
    }
}
