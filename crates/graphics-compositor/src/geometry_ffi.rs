//! Private geometry.h boundary for borrowed vertex and output storage.
#![allow(unsafe_code, reason = "C vertex arrays and libSystem math functions")]

use crate::geometry::{self, MAX_TRIANGLES, Point, Rect};
use core::mem::MaybeUninit;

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
/// Both fields must come from a live draw. A nonzero handle requires an
/// initialized mip mix. A mix that is not positive also requires a count.
// SAFETY: Unique definition matching geometry.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_tracks_read(
    handle: u32,
    next_mix: &MaybeUninit<f32>,
    count: &MaybeUninit<u32>,
) -> bool {
    geometry::tracks_read(
        handle,
        // SAFETY: Only read the mix for a texture with a handle.
        || unsafe { next_mix.assume_init() },
        // SAFETY: Only a base-level read requests the vertex count.
        || unsafe { count.assume_init() },
    )
}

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

/// # Safety
/// The draw owns count vertices and optional validity bytes. Only valid
/// vertices need initialized positions. The output is separate, writable
/// storage for three vertices per source triangle. The clip is exclusive.
/// The native transform computes one coordinate with the original FP flags.
// SAFETY: Unique geometry.h export. Called after the vertex ring capacity check.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_vertices(
    vertices: *const Vertex,
    valid: *const u8,
    count: u32,
    strip: bool,
    width: u32,
    height: u32,
    transform: extern "C" fn(f32, f32, f32) -> f32,
    output: *mut Vertex,
    clip: *mut Rect,
) -> u32 {
    let count = count as usize;
    let allowed = |i: usize| {
        // SAFETY: Both callers enumerate only indices below count.
        valid.is_null() || unsafe { valid.add(i).read() != 0 }
    };
    let sx = 2.0 / width as f32;
    let sy = 2.0 / height as f32;
    let mut written = 0;
    for indices in geometry::triangles(count, strip) {
        if !indices.into_iter().all(allowed) {
            continue;
        }
        for i in indices {
            // SAFETY: Each valid triangle has three reserved output slots.
            // Copy the remaining attributes without reading them as Rust values.
            unsafe {
                let dst = output.add(written);
                vertices.add(i).copy_to_nonoverlapping(dst, 1);
                let [x, y] = (&raw const (*dst).xy).read();
                (&raw mut (*dst).xy).write([transform(x, sx, -1.0), transform(-y, sy, 1.0)]);
            }
            written += 1;
        }
    }
    if written == 0 {
        return 0;
    }
    let points = (0..count).filter(|&i| allowed(i)).map(|i| {
        // SAFETY: Valid slots have initialized positions.
        unsafe { (&raw const (*vertices.add(i)).xy).read() }
    });
    // SAFETY: The caller supplies one initialized clip rectangle.
    let original = unsafe { clip.read() };
    let Some(rect) = geometry::scissor(original, points) else {
        return 0;
    };
    // SAFETY: The clip remains exclusively borrowed through return.
    unsafe { clip.write(rect) };
    written as u32
}

/// # Safety
/// The synchronous, locked switch reader accepts a static C string.
// SAFETY: Unique geometry.h export with a checked by-value source.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_blur_source(
    source: geometry::BlurSource,
    off: unsafe extern "C" fn(*const core::ffi::c_char) -> bool,
) -> bool {
    // SAFETY: The literal is NUL-terminated and valid throughout the call.
    source.eligible(|| unsafe { off(c"blurtmu".as_ptr()) })
}

/// # Safety
/// Exclusively lend the initialized crop. Supply a synchronous RGBA16F
/// size query which cannot access the crop, reenter or unwind.
// SAFETY: Unique definition matching geometry.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_measure_blur(
    out: &mut geometry::Crop,
    bounds: Rect,
    size: unsafe extern "C" fn(u32, u32) -> u32,
) -> bool {
    // SAFETY: The caller's query accepts the clipped footprint dimensions.
    out.measure(bounds, |w, h| unsafe { size(w, h) })
}
