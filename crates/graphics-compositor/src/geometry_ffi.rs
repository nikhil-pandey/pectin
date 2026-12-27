//! Private geometry.h boundary for borrowed vertex and output storage.
#![allow(unsafe_code, reason = "C vertex arrays and libSystem math functions")]

use crate::geometry::{self, MAX_TRIANGLES, Point, Rect};

// SAFETY: math.h functions on both targets, defined for every float input.
unsafe extern "C" {
    pub(super) safe fn floorf(x: f32) -> f32;
    pub(super) safe fn ceilf(x: f32) -> f32;
}

// Access only the fields used by this operation. Inactive attributes and
// rejected vertices need not contain initialized floats.
#[repr(C)]
struct Vertex {
    xy: Point,
    uv: Point,
    unused: [f32; 6],
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Vertex>() == 40 && align_of::<Vertex>() == 4);
    assert!(offset_of!(Vertex, xy) == 0 && offset_of!(Vertex, uv) == 8);
};

/// # Safety
/// Supply count stable vertices and optionally count validity bytes. All
/// selected UV pairs and taps offset pairs must be initialized. The output
/// must be writable, disjoint and aligned. The optional callback is pure.
// SAFETY: Unique geometry.h export.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_footprint(
    vertices: *const Vertex,
    valid: *const u8,
    count: u32,
    offsets: *const Point,
    taps: u32,
    width: u32,
    height: u32,
    normalized: bool,
    blur_scale: Option<extern "C" fn(f32, f32, f32) -> f32>,
    output: *mut Rect,
) -> bool {
    let coordinates = (0..count as usize).filter_map(|i| {
        // SAFETY: The caller supplies count entries. Ignore invalid UVs only on the blur crop path.
        if !valid.is_null() && unsafe { valid.add(i).read() } == 0 {
            return None;
        }
        // SAFETY: Read only this selected vertex's initialized pair.
        Some(unsafe { (&raw const (*vertices.add(i)).uv).read() })
    });
    let offsets = if taps == 0 {
        &[]
    } else {
        // SAFETY: stage validation admits at most eight initialized pairs.
        unsafe { core::slice::from_raw_parts(offsets, taps as usize) }
    };
    let Some(rect) = geometry::footprint(
        coordinates,
        offsets,
        [width, height],
        normalized,
        blur_scale,
    ) else {
        return false;
    };
    // SAFETY: The caller provides one independent output rectangle.
    unsafe { output.write(rect) };
    true
}

#[repr(C)]
struct Coverage {
    touched: i32,
    full: i32,
}
const _: () = {
    assert!(size_of::<Coverage>() == 8 && align_of::<Coverage>() == 4);
    assert!(
        core::mem::offset_of!(Coverage, touched) == 0 && core::mem::offset_of!(Coverage, full) == 4
    );
};
const WHOLE_DRAW: Coverage = Coverage {
    touched: -1,
    full: 0,
};

/// # Safety
/// Supply enough stable vertices and optional validity bytes for the strip
/// or list. All referenced positions must be initialized for valid triangles.
/// The two arrays must be initialized, exclusive and separate from inputs.
// SAFETY: Unique geometry.h export. A negative count requests the original whole-draw coverage.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cover(
    vertices: *const Vertex,
    valid: *const u8,
    strip: bool,
    count: u32,
    opaque: bool,
    clip: Rect,
    touch: *mut [Rect; MAX_TRIANGLES],
    full: *mut [Rect; MAX_TRIANGLES / 2],
) -> Coverage {
    if count as usize > MAX_TRIANGLES {
        return WHOLE_DRAW;
    }
    let triangles = (0..count as usize).map(|t| {
        let start = if strip { t } else { 3 * t };
        // SAFETY: draw_locked derives triangle count from the supplied vertex count.
        if !valid.is_null() && (start..start + 3).any(|i| unsafe { valid.add(i).read() } == 0) {
            return None;
        }
        Some(core::array::from_fn(|i| {
            // SAFETY: The validity check above precedes every position read.
            unsafe { (&raw const (*vertices.add(start + i)).xy).read() }
        }))
    });
    // SAFETY: The caller holds g_lock and supplies separate static scratch arrays.
    let (touch, full) = unsafe { (&mut *touch, &mut *full) };
    match geometry::cover(triangles, opaque, clip, touch, full) {
        Some((nt, nf)) => Coverage {
            touched: nt as i32,
            full: nf as i32,
        },
        None => WHOLE_DRAW,
    }
}
