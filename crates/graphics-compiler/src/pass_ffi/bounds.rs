//! WindowServer bounds from the pass's retained uploads and mirrors.
//! The encoder owns this recording until it publishes the final job.

use super::Record;
use crate::render::{self, Position, Transform};
use crate::resources::position_offset;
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
    pub(super) vertex: *const Buffer,
    pub(super) matrix: *const Buffer,
    pub(super) index: *const Buffer,
    pub(super) voff: u32,
    pub(super) moff: u32,
    pub(super) ioff: u32,
    pub(super) count: u32,
    pub(super) index_bytes: u32,
    pub(super) vertex_bytes: u32,
    pub(super) clip: Rect,
    pub(super) strip: bool,
}

struct Bounds<L> {
    width: u32,
    height: u32,
    job: *mut c_void,
    lookup: L,
}

const _: () = {
    assert!(size_of::<Draw>() == 72 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, vertex) == 0 && offset_of!(Draw, matrix) == 8);
    assert!(offset_of!(Draw, index) == 16 && offset_of!(Draw, voff) == 24);
    assert!(offset_of!(Draw, moff) == 28 && offset_of!(Draw, ioff) == 32);
    assert!(offset_of!(Draw, count) == 36 && offset_of!(Draw, index_bytes) == 40);
    assert!(offset_of!(Draw, vertex_bytes) == 44 && offset_of!(Draw, clip) == 48);
    assert!(offset_of!(Draw, strip) == 64);
};

impl<L: Fn(u32, u32, &mut usize) -> *const u8> Bounds<L> {
    /// # Safety
    /// Each non-null BO and its mapping or uploaded mirror must satisfy
    /// bound_draws' contract through the end of this draw.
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
                map = (self.lookup)((*bo).handle, (*bo).offset, &mut size);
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
    /// Uphold bound_draws' contract for the current immutable record.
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
/// Supply an unsubmitted pass with exclusive access to the job and its
/// 64 retained draw records. Keep mappings and successful mirror lookups
/// valid for the reported lengths. Referenced transforms, positions and
/// indices must be initialized and immutable throughout.
unsafe fn bound_draws(pass: *mut Record, lookup: impl Fn(u32, u32, &mut usize) -> *const u8) {
    // SAFETY: The encoder owns this open pass before publication.
    if pass.is_null() || unsafe { (*pass).failed } {
        return;
    }
    // SAFETY: Read only the shape, extent and current job fields. No job
    // reference outlives the snapshot or overlaps later coverage updates.
    let (shape, width, height, job) = unsafe {
        (
            Record::shape(pass),
            (*pass).width,
            (*pass).height,
            (&raw mut (*pass).job).cast(),
        )
    };
    // SAFETY: All draws have completed encoding and this encoder retains
    // the job exclusively until it finishes publishing its bounds.
    let (count, bbox_only) = unsafe { (v3d::job_draw_count(job), v3d::job_bbox_only(job)) };
    if !shape.can_bound(count, width, height, bbox_only) {
        return;
    }
    let bounds = Bounds {
        width,
        height,
        job,
        lookup,
    };
    // SAFETY: Admission bounds the prefix to 64 records, disjoint from the
    // job. Disable coverage on the first failed draw while preserving the
    // updates made by the completed prefix.
    unsafe {
        let draws = &(*pass).qc;
        v3d::set_job_tile_cover(job, true);
        for draw in &draws[..count as usize] {
            if !bounds.draw(draw) {
                v3d::set_job_tile_cover(job, false);
                return;
            }
        }
    }
    if v3d::tracing() {
        // SAFETY: The job remains exclusive after all coverage updates.
        let (count, [x0, y0, x1, y1]) = unsafe { (v3d::job_draw_count(job), v3d::job_bounds(job)) };
        render::draw::trace(|dst| write!(dst, "Q{count}/b{x0},{y0},{x1},{y1}"));
    }
}

type Lookup = unsafe extern "C" fn(*mut c_void, u32, u32, *mut usize) -> *const c_void;

/// # Safety
/// Lend a pass satisfying bound_draws or null. A supplied mirror lookup
/// must be synchronous and retain neither its size slot nor job access.
// SAFETY: Sole implementation of the WindowServer coverage entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_ws_bound_draws(
    pass: *mut Record,
    lookup: Option<Lookup>,
    context: *mut c_void,
) {
    if let Some(lookup) = lookup {
        // SAFETY: The encoder retains the pass and its mirror callback
        // returns immutable storage for the duration of this call.
        unsafe {
            bound_draws(pass, |handle, va, size| {
                lookup(context, handle, va, size).cast()
            })
        };
    }
}
