//! WindowServer bounds from the pass's retained uploads and mirrors.
//! See mfrp_ws_bound_draws and rp_qc_input in graphics/compiler/mfcs.c.

use crate::render::{self, Position, Transform};
use crate::resources::{Job, position_offset};
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler as v3d;
use std::io::Write;

#[cfg(native_mip_cache)]
pub(super) mod mip;

type Rect = [i32; 4];

#[repr(C)]
#[cfg_attr(native_mip_cache, derive(Clone, Copy, Default))]
pub(super) struct Draw {
    vertex: *const Buffer,
    matrix: *const Buffer,
    index: *const Buffer,
    voff: u32,
    moff: u32,
    ioff: u32,
    count: u32,
    index_bytes: u32,
    vertex_bytes: u32,
    clip: Rect,
    strip: bool,
}

#[repr(C)]
struct Bounds {
    shape: Job,
    width: u32,
    height: u32,
    count: u32,
    bbox_only: bool,
    draws: *const Draw,
    job: *mut c_void,
    tile_cover: *mut bool,
    lookup: unsafe extern "C" fn(*mut c_void, u32, u32, *mut usize) -> *const u8,
    context: *mut c_void,
}

const _: () = {
    assert!(size_of::<Draw>() == 72 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, vertex) == 0 && offset_of!(Draw, matrix) == 8);
    assert!(offset_of!(Draw, index) == 16 && offset_of!(Draw, voff) == 24);
    assert!(offset_of!(Draw, moff) == 28 && offset_of!(Draw, ioff) == 32);
    assert!(offset_of!(Draw, count) == 36 && offset_of!(Draw, index_bytes) == 40);
    assert!(offset_of!(Draw, vertex_bytes) == 44 && offset_of!(Draw, clip) == 48);
    assert!(offset_of!(Draw, strip) == 64);
    assert!(size_of::<Bounds>() == 80 && align_of::<Bounds>() == 8);
    assert!(offset_of!(Bounds, shape) == 0 && offset_of!(Bounds, width) == 20);
    assert!(offset_of!(Bounds, height) == 24 && offset_of!(Bounds, count) == 28);
    assert!(offset_of!(Bounds, bbox_only) == 32 && offset_of!(Bounds, draws) == 40);
    assert!(offset_of!(Bounds, job) == 48 && offset_of!(Bounds, tile_cover) == 56);
    assert!(offset_of!(Bounds, lookup) == 64 && offset_of!(Bounds, context) == 72);
};

impl Bounds {
    /// # Safety
    /// Each non-null BO and its mapping or uploaded mirror must satisfy
    /// pectin_bound_draws' contract through the end of this draw.
    unsafe fn input(&self, bo: *const Buffer, offset: u32, need: u32) -> Option<*const u8> {
        if bo.is_null() {
            return None;
        }
        // SAFETY: An upload supplies its map and size. Only retained client
        // wrappers without a map require the mirror lookup by handle and VA.
        let (map, size) = unsafe {
            let mut size = (*bo).size as usize;
            let mut map = (*bo).map.cast_const().cast::<u8>();
            if map.is_null() {
                map = (self.lookup)(self.context, (*bo).handle, (*bo).offset, &mut size);
            }
            (map, size)
        };
        let offset = offset as usize;
        if map.is_null() || offset > size || need as usize > size - offset {
            return None;
        }
        Some(map.wrapping_add(offset))
    }

    /// # Safety
    /// Uphold pectin_bound_draws' contract for the current immutable record.
    unsafe fn draw(&self, draw: &Draw) -> bool {
        let publish = |rects: &[Rect]| {
            // SAFETY: V3D consumes only this initialized list, updating the
            // separate job before the next draw. No full tiles are claimed.
            unsafe {
                pectin_graphics_v3d::compiler::cover_job(
                    self.job,
                    rects.as_ptr().cast(),
                    rects.len() as u32,
                    ptr::null(),
                    0,
                );
            }
            true
        };
        if draw.clip[2] != 0 {
            return publish(core::slice::from_ref(&draw.clip));
        }
        if draw.count == 0 {
            return false;
        }
        // SAFETY: Resolve all three retained inputs in order before testing
        // for a missing upload. Never inspect the caller's original setBytes.
        let (vertices, matrix, indices) = unsafe {
            (
                self.input(draw.vertex, draw.voff, draw.vertex_bytes),
                self.input(draw.matrix, draw.moff, size_of::<Transform>() as u32),
                self.input(
                    draw.index,
                    draw.ioff,
                    draw.index_bytes.wrapping_mul(draw.count),
                ),
            )
        };
        let (Some(vertices), Some(matrix)) = (vertices, matrix) else {
            return false;
        };
        if draw.index_bytes != 0 && indices.is_none() {
            return false;
        }
        // SAFETY: The mapped matrix spans 16 initialized floats. Upload
        // offsets need not be aligned for this or subsequent index reads.
        let transform = unsafe { matrix.cast::<Transform>().read_unaligned() };
        let position = |i: u32| {
            // SAFETY: coverage requests i < count <= 192. An indexed draw
            // has a checked mapping for exactly count 16- or 32-bit indices.
            let index = unsafe {
                match (indices, draw.index_bytes) {
                    (Some(p), 2) => u32::from(p.cast::<u16>().add(i as usize).read_unaligned()),
                    (Some(p), 4) => p.cast::<u32>().add(i as usize).read_unaligned(),
                    _ => i,
                }
            };
            let Some(offset) = position_offset(index, draw.index_bytes, draw.vertex_bytes) else {
                return Position([0.0; 4]);
            };
            // SAFETY: Only the four referenced floats are in use. The rest
            // of the stride and unreferenced vertices can be uninitialized.
            unsafe {
                vertices
                    .add(offset as usize)
                    .cast::<Position>()
                    .read_unaligned()
            }
        };
        render::coverage(
            transform,
            self.width,
            self.height,
            draw.count,
            draw.strip,
            position,
        )
        .is_some_and(|coverage| publish(&coverage.rects[..coverage.count as usize]))
    }
}

/// # Safety
/// The pass owns a live V3D job and its tile_cover field exclusively. Lend
/// the disjoint initialized 64-record table and retain all referenced BOs
/// throughout. Mappings and successful lookups cover the reported sizes.
/// Matrices, active indices and referenced positions must be initialized
/// and immutable. Callbacks are synchronous and never unwind or retain inputs.
// SAFETY: Sole implementation of pectin_bound_draws in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bound_draws(bounds: &Bounds) -> bool {
    if !bounds
        .shape
        .can_bound(bounds.count, bounds.width, bounds.height, bounds.bbox_only)
    {
        return false;
    }
    // SAFETY: Admission bounds the prefix to 64 records. No borrow of the
    // job overlaps a V3D update. Disable coverage on the first failed draw,
    // preserving the updates from the completed prefix.
    unsafe {
        let draws = core::slice::from_raw_parts(bounds.draws, bounds.count as usize);
        bounds.tile_cover.write(true);
        for draw in draws {
            if !bounds.draw(draw) {
                bounds.tile_cover.write(false);
                return false;
            }
        }
    }
    if v3d::tracing() {
        // SAFETY: All admitted draws have updated the retained job's
        // coverage, and the caller still owns it exclusively.
        let (count, [x0, y0, x1, y1]) =
            unsafe { (v3d::job_draw_count(bounds.job), v3d::job_bounds(bounds.job)) };
        render::draw::trace(|dst| write!(dst, "Q{count}/b{x0},{y0},{x1},{y1}"));
    }
    true
}
