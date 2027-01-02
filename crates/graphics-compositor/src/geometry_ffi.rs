//! Private geometry.h boundary for borrowed vertex and output storage.
#![allow(
    unsafe_code,
    reason = "C vertex arrays, libSystem math and ARM64 FP contraction"
)]

use crate::geometry::{self, MAX_TRIANGLES, Point, Rect, Vertex};
use crate::{batch::SurfaceRef, drawing_ffi::inputs::Inputs, order::Raster};
// SAFETY: math.h functions on both targets, defined for every float input.
unsafe extern "C" {
    pub(super) safe fn floorf(x: f32) -> f32;
    pub(super) safe fn ceilf(x: f32) -> f32;
}

// Preserve the single rounding of the ARM64 vertex, blur and contrast
// expressions. The Intel Metal build rounds the product separately.
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(crate) fn scale_and_add(coordinate: f32, scale: f32, offset: f32) -> f32 {
    use core::arch::aarch64::{vdup_n_f32, vfma_f32, vget_lane_f32};
    // SAFETY: The target guarantees NEON. The inputs are duplicated in
    // both lanes and only the result in lane zero is returned.
    unsafe {
        let value = vfma_f32(
            vdup_n_f32(offset),
            vdup_n_f32(coordinate),
            vdup_n_f32(scale),
        );
        vget_lane_f32::<0>(value)
    }
}

#[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
pub(crate) fn scale_and_add(coordinate: f32, scale: f32, offset: f32) -> f32 {
    coordinate * scale + offset
}

// The workload also checks the separate multiply and add of an unoptimized build.
#[derive(Clone, Copy)]
pub(crate) enum Transform {
    Metal,
    #[cfg(native_compositor_unit)]
    Separate,
}

impl Transform {
    pub(crate) fn apply(self, point: f32, scale: f32, offset: f32) -> f32 {
        match self {
            Self::Metal => scale_and_add(point, scale, offset),
            #[cfg(native_compositor_unit)]
            Self::Separate => point * scale + offset,
        }
    }
}

impl Inputs {
    /// # Safety
    /// Lend a live draw with initialized identities through the last
    /// texture slot, including any intervening slot without a sampler.
    pub(crate) unsafe fn references(&self, reads: &mut [SurfaceRef]) {
        for (out, source) in reads.iter_mut().zip(self.textures) {
            // SAFETY: render.h checks the two identity words at offset zero.
            *out = unsafe { (*source).reference };
        }
    }

    /// # Safety
    /// Supply a nonempty image or blur read. The first texture must have
    /// initialized dimensions and sampling mode. Only blur reads use taps.
    unsafe fn footprint(&self, blur: bool) -> Footprint {
        let source = self.textures[0];
        // SAFETY: The draw holds these fields stable through measurement.
        unsafe {
            Footprint {
                vertices: *self.vertices,
                valid: core::ptr::null(),
                count: *self.count,
                offsets: self.offsets,
                taps: if blur { *self.taps as u32 } else { 0 },
                width: (*source).width,
                height: (*source).height,
                normalized: (*source).normalized != 0,
            }
        }
    }

    /// # Safety
    /// Supply an image or blur draw per mfws.h. A base-level BO read
    /// requires initialized UVs even at vertices rejected by the draw.
    /// A blur supplies the normalized number of initialized tap pairs.
    pub(crate) unsafe fn area(&self, blur: bool) -> Option<(Raster, Rect)> {
        let source = self.textures[0];
        // SAFETY: Image and blur draws always expose the first handle.
        let handle = unsafe { (*source).reference.handle };
        if !geometry::tracks_read(
            handle,
            // SAFETY: A BO-backed image supplies its mip mix.
            || unsafe { (*source).next_mix },
            // SAFETY: Only a base-level read requests the vertex count.
            || unsafe { *self.count },
        ) {
            return None;
        }
        // SAFETY: Only a nonempty, base-level read reaches the UVs.
        let input = unsafe { self.footprint(blur) };
        // SAFETY: The draw retains all UVs and offsets through measurement.
        let rect = unsafe { input.measure(None) }?;
        // SAFETY: A known footprint has a live BO and raster layout.
        let raster = unsafe {
            Raster {
                handle,
                va: (*source).va,
                offset: (*source).offset,
                width: input.width,
                height: input.height,
                pitch: (*source).pitch,
            }
        };
        Some((raster, rect))
    }

    /// # Safety
    /// Supply an eligible blur and a live validity array or null.
    pub(crate) unsafe fn crop(&self, crop: &mut geometry::Crop, transform: Transform) -> bool {
        // SAFETY: Only an admitted blur has initialized taps and validity.
        let mut input = unsafe { self.footprint(true) };
        // SAFETY: The optional validity array covers all vertex slots.
        input.valid = unsafe { *self.valid };
        // SAFETY: Every selected UV and tap pair is initialized.
        let bounds = unsafe { input.measure(Some(transform)) };
        bounds.is_some_and(|bounds| crop.measure(bounds, crate::v3d::blur_uif_bytes))
    }
}

struct Footprint {
    vertices: *const Vertex,
    valid: *const u8,
    count: u32,
    offsets: *const Point,
    taps: u32,
    width: u32,
    height: u32,
    normalized: bool,
}

impl Footprint {
    /// # Safety
    /// Supply count stable vertices, optional validity bytes, initialized
    /// UVs at selected slots and taps initialized offset pairs.
    unsafe fn measure(&self, crop: Option<Transform>) -> Option<Rect> {
        let coordinates = (0..self.count as usize).filter_map(|i| {
            // SAFETY: The caller supplies count entries. Ignore invalid UVs only on the blur crop path.
            if !self.valid.is_null() && unsafe { self.valid.add(i).read() } == 0 {
                return None;
            }
            // SAFETY: Read only this selected vertex's initialized pair.
            Some(unsafe { (&raw const (*self.vertices.add(i)).uv).read() })
        });
        let offsets = if self.taps == 0 {
            &[]
        } else {
            // SAFETY: stage validation admits at most eight initialized pairs.
            unsafe { core::slice::from_raw_parts(self.offsets, self.taps as usize) }
        };
        geometry::footprint(
            coordinates,
            offsets,
            [self.width, self.height],
            self.normalized,
            crop,
        )
    }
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

#[repr(C)]
pub(crate) struct CoverageInputs {
    pub(crate) vertices: *const Vertex,
    pub(crate) valid: *const u8,
    pub(crate) touch: *mut [Rect; MAX_TRIANGLES],
    pub(crate) full: *mut [Rect; MAX_TRIANGLES / 2],
    pub(crate) strip: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<CoverageInputs>() == 40 && align_of::<CoverageInputs>() == 8);
    assert!(offset_of!(CoverageInputs, vertices) == 0 && offset_of!(CoverageInputs, valid) == 8);
    assert!(offset_of!(CoverageInputs, touch) == 16 && offset_of!(CoverageInputs, full) == 24);
    assert!(offset_of!(CoverageInputs, strip) == 32 && MAX_TRIANGLES == 512);
};

impl CoverageInputs {
    /// # Safety
    /// The validated draw owns count vertices and optional validity bytes.
    /// The active slot reserves three output vertices per source triangle
    /// in a mapped range separate from every input and the clip rectangle.
    pub(crate) unsafe fn emit(
        &self,
        fields: &Inputs,
        target: &crate::display::Target,
        transform: Transform,
        output: *mut Vertex,
        clip: &mut Rect,
    ) -> u32 {
        let input = VertexList {
            vertices: self.vertices,
            valid: self.valid,
            // SAFETY: Raster admission has validated the vertex count.
            count: unsafe { *fields.count },
            strip: self.strip,
        };
        // SAFETY: The admitted streams cover this draw.
        unsafe {
            emit(
                input,
                [target.width, target.height],
                transform,
                output,
                clip,
            )
        }
    }

    /// # Safety
    /// Supply the exclusive job immediately after encoding these triangles.
    /// Hold g_lock across measurement and the V3D coverage update, retaining
    /// the source vertices, validity flags and disjoint scratch rectangles.
    pub(crate) unsafe fn record(
        self,
        job: *mut core::ffi::c_void,
        count: u32,
        opaque: bool,
        clip: Rect,
    ) {
        // SAFETY: render.h projects the admitted geometry and scratch arrays.
        let coverage = unsafe { self.measure(count, opaque, clip) };
        let (touch, touched, full) = if coverage.touched < 0 {
            (core::ptr::from_ref(&clip).cast(), 1, core::ptr::null())
        } else {
            (
                self.touch.cast_const().cast(),
                coverage.touched as u32,
                self.full.cast_const().cast(),
            )
        };
        // SAFETY: The initialized prefixes or the single clip live until
        // V3D returns. The whole-draw case always has zero full rectangles.
        unsafe { crate::v3d::cover_job(job, touch, touched, full, coverage.full as u32) }
    }

    /// # Safety
    /// Supply stable vertices and optional validity bytes for count triangles.
    /// Only valid positions are read. Both scratch arrays must be initialized,
    /// disjoint from the inputs and exclusively writable.
    unsafe fn measure(&self, count: u32, opaque: bool, clip: Rect) -> Coverage {
        let Self {
            vertices,
            valid,
            touch,
            full,
            strip,
        } = *self;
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
}

struct VertexList {
    vertices: *const Vertex,
    valid: *const u8,
    count: u32,
    strip: bool,
}

/// # Safety
/// Supply count live vertices and optional validity bytes. Only valid
/// positions are read. The output has three slots per triangle, disjoint
/// from the input and the exclusive clip.
unsafe fn emit(
    input: VertexList,
    [width, height]: [u32; 2],
    transform: Transform,
    output: *mut Vertex,
    clip: *mut Rect,
) -> u32 {
    let VertexList {
        vertices,
        valid,
        count,
        strip,
    } = input;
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
                (&raw mut (*dst).xy)
                    .write([transform.apply(x, sx, -1.0), transform.apply(-y, sy, 1.0)]);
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
