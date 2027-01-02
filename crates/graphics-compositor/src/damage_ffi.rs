//! Native callers lend the damage table under gRvSdLock for one synchronous call.
#![allow(
    unsafe_code,
    reason = "Private damage.h exports and strided vertex reads"
)]

use crate::damage::{self, Damage, Rectangles};
use crate::geometry::{self, Point, Rect};

#[cfg(test)]
mod tests;

/// # Safety
/// If coverage is needed, supply count readable int[4] entries disjoint
/// from out. A declined request can have a null damage pointer.
pub(crate) unsafe fn copy_scanout(rects: *const Rect, count: i32, out: &mut [Rect]) -> bool {
    if count <= 0 || out.len() != count as usize || rects.is_null() || !rects.is_aligned() {
        return false;
    }
    // SAFETY: scanout.h supplies this many initialized int[4] entries
    // once an operation needs coverage. display.h verifies the layout.
    // Copy before a callback can modify the job or the client storage.
    let rects = unsafe { core::slice::from_raw_parts(rects, out.len()) };
    out.copy_from_slice(rects);
    true
}

// SAFETY: Unique by-value export matching damage.h. The caller can reject an
// unsupported surface before acquiring the lock.
#[unsafe(no_mangle)]
extern "C" fn pectin_damage_trackable(id: u32, width: u32, height: u32) -> bool {
    damage::trackable(id, width, height)
}

/// # Safety
/// Exclusively lend the zero-initialized or previously updated table under gRvSdLock.
// SAFETY: Unique export matching damage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_damage_break(table: &mut Damage, id: u32) {
    table.invalidate(id);
}

struct Vertices {
    xy: *const f32,
    stride: u32,
    valid: *const u8,
    count: usize,
    strip: bool,
}

/// # Safety
/// Exclusively lend the initialized table under gRvSdLock. Supply count stable
/// vertices with stride measured in floats and optionally count validity bytes.
/// Positions of valid vertices must be initialized, aligned and readable in the
/// same allocation. Both inputs are independent of the table.
// SAFETY: Unique export matching damage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_damage_draw(
    table: &mut Damage,
    id: u32,
    width: u32,
    height: u32,
    xy: *const f32,
    stride: u32,
    valid: *const u8,
    count: usize,
    strip: bool,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) {
    let vertices = Vertices {
        xy,
        stride,
        valid,
        count,
        strip,
    };
    // SAFETY: The native draw lends the active vertex fields and validity mask.
    unsafe {
        draw(
            table,
            id,
            [width, height],
            Rect { x0, y0, x1, y1 },
            vertices,
        )
    }
}

/// # Safety
/// Keep the optional validity bytes and the aligned XY pairs of every valid
/// vertex readable through the draw. Each stride counts floats.
unsafe fn draw(table: &mut Damage, id: u32, size: [u32; 2], clip: Rect, vertices: Vertices) {
    let Vertices {
        xy,
        stride,
        valid,
        count,
        strip,
    } = vertices;
    // Delay every read until a matching record exists. Rejected vertices in
    // device.m can have uninitialized positions.
    let allowed = |i: usize| {
        // SAFETY: geometry::triangles only yields indices below count.
        valid.is_null() || unsafe { valid.add(i).read() != 0 }
    };
    let triangles = geometry::triangles(count, strip).filter_map(|indices| {
        if !indices.into_iter().all(allowed) {
            return None;
        }
        Some(indices.into_iter().map(|i| {
            // SAFETY: Valid vertices have an initialized XY pair at this stride.
            unsafe { xy.add(i * stride as usize).cast::<Point>().read() }
        }))
    });
    table.draw(id, size, clip, triangles);
}

/// # Safety
/// Exclusively lend the initialized table under gRvSdLock and separate writable
/// storage for 96 int[4] rectangles. Only the returned prefix is initialized.
// SAFETY: Unique export matching damage.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_damage_take(
    table: &mut Damage,
    id: u32,
    width: u32,
    height: u32,
    seed: u32,
    fresh: bool,
    out: &mut Rectangles,
) -> i32 {
    table.take(id, [width, height], seed, fresh, out)
}
