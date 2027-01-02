//! Borrow only the selected fields of native vertex buffers during a pull.
#![allow(
    unsafe_code,
    reason = "native/encoder.h and native/projection.h vertex storage"
)]

use crate::encoder::Geometry;
use crate::sampling::Vertex;
use crate::vertex::project::{self, Transform};
use crate::vertex::{self, Inputs, Pulled, Request, Sources};
use core::mem::{MaybeUninit, offset_of};

const _: () = {
    assert!(size_of::<Sources>() == 5 && align_of::<Sources>() == 1);
    assert!(offset_of!(Sources, position) == 0 && offset_of!(Sources, texture0) == 1);
    assert!(offset_of!(Sources, texture1) == 2 && offset_of!(Sources, color) == 3);
    assert!(offset_of!(Sources, transform) == 4);
    assert!(size_of::<Request>() == 32 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, count) == 0 && offset_of!(Request, index_bytes) == 8);
    assert!(offset_of!(Request, index_type) == 16 && offset_of!(Request, shader) == 24);
    assert!(offset_of!(Request, indexed) == 28 && offset_of!(Request, packed) == 29);
    assert!(size_of::<Inputs>() == 40 && align_of::<Inputs>() == 8);
    assert!(offset_of!(Inputs, count) == 0 && offset_of!(Inputs, geometry) == 8);
    assert!(offset_of!(Inputs, sources) == 24 && offset_of!(Inputs, texture_matrix) == 29);
    assert!(offset_of!(Inputs, wide) == 31 && offset_of!(Inputs, valid) == 32);
};

/// # Safety
/// Lend both initialized pipeline arrays and the active configuration bytes
/// (matrix flags and, after validation, the record kind) until return.
// SAFETY: The encoder retains all three bindings for native/projection.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_vertex_inputs(
    request: Request,
    formats: &[u8; 8],
    buffers: &[u8; 8],
    config: Buffer,
) -> Inputs {
    // SAFETY: The native renderer supplies initialized pipeline and configuration fields.
    unsafe { prepare_inputs(request, formats, buffers, config) }
}

/// # Safety
/// If present, the first three configuration bytes within the buffer must be initialized.
unsafe fn prepare_inputs(
    request: Request,
    formats: &[u8; 8],
    buffers: &[u8; 8],
    config: Buffer,
) -> Inputs {
    let length = if config.base.is_null() {
        0
    } else {
        config.length
    };
    request.prepare(formats, buffers, length, |index| {
        assert!(index < length);
        // SAFETY: The encoder lends each selected byte within this binding.
        unsafe { *config.base.add(index) }
    })
}

#[repr(C)]
struct Buffer {
    base: *const u8,
    length: usize,
}

#[repr(C)]
struct Attribute {
    buffer: Buffer,
    stride: u32,
    offset: u16,
    format: u8,
    per_vertex: bool,
}

#[repr(C)]
struct Draw {
    indices: *const u8,
    start: usize,
    count: usize,
    primitive: usize,
    base: i64,
    records: Buffer,
    geometry: Geometry,
    attributes: [Attribute; 4],
    wide: bool,
    tint: bool,
}

#[repr(C)]
struct Batch {
    primitives: usize,
    maximum: f32,
}

const _: () = {
    assert!(size_of::<Buffer>() == 16 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, base) == 0 && offset_of!(Buffer, length) == 8);
    assert!(size_of::<Attribute>() == 24 && align_of::<Attribute>() == 8);
    assert!(offset_of!(Attribute, buffer) == 0 && offset_of!(Attribute, stride) == 16);
    assert!(offset_of!(Attribute, offset) == 20 && offset_of!(Attribute, format) == 22);
    assert!(offset_of!(Attribute, per_vertex) == 23);
    assert!(size_of::<Draw>() == 176 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, indices) == 0 && offset_of!(Draw, start) == 8);
    assert!(offset_of!(Draw, count) == 16 && offset_of!(Draw, primitive) == 24);
    assert!(offset_of!(Draw, base) == 32 && offset_of!(Draw, records) == 40);
    assert!(offset_of!(Draw, geometry) == 56 && offset_of!(Draw, attributes) == 72);
    assert!(offset_of!(Draw, wide) == 168 && offset_of!(Draw, tint) == 169);
    assert!(size_of::<Transform>() == 128 && align_of::<Transform>() == 8);
    assert!(offset_of!(Transform, matrix) == 0 && offset_of!(Transform, texture) == 64);
    assert!(offset_of!(Transform, viewport) == 96);
    assert!(size_of::<Batch>() == 16 && align_of::<Batch>() == 8);
    assert!(offset_of!(Batch, primitives) == 0 && offset_of!(Batch, maximum) == 8);
};

/// # Safety
/// Lend the 64-byte MVP when present, the active texture matrix fields
/// when the MVP is usable and a disjoint zeroed transform with the optional
/// viewport. Both bindings stay live for the call and may share storage.
// SAFETY: Unique native/projection.h symbol. The encoder retains the bindings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_vertex_transform(
    mvp: Buffer,
    buffer: Buffer,
    first: bool,
    second: bool,
    width: usize,
    height: usize,
    out: &mut Transform,
) -> bool {
    if mvp.base.is_null() || mvp.length < 64 {
        return false;
    }
    // SAFETY: The full matrix is present. Buffer offsets can be unaligned.
    out.matrix = unsafe { mvp.base.cast::<[f32; 16]>().read_unaligned() };
    if !project::usable(&out.matrix) {
        return false;
    }
    let available = if buffer.base.is_null() {
        0
    } else {
        buffer.length
    };
    out.configure(
        [first, second],
        available,
        |count| {
            let mut values = [0.; 8];
            // SAFETY: configure checked the length and requested four or eight
            // floats. Copy as bytes to accommodate unaligned vertex bindings.
            unsafe {
                buffer
                    .base
                    .copy_to_nonoverlapping(values.as_mut_ptr().cast(), count * 4)
            };
            values
        },
        [width, height],
    );
    true
}

impl Buffer {
    /// # Safety
    /// Bind initialized coordinate and color fields of any complete record.
    unsafe fn pull(&self, layout: &Geometry, index: usize) -> Pulled {
        let Some((coordinates, color)) = layout.fields(self.length, index) else {
            return Pulled::default();
        };
        if self.base.is_null() {
            return Pulled::default();
        }
        // SAFETY: fields checked both ranges against the complete record.
        // The intervening diameter and trailing padding are not borrowed.
        unsafe {
            layout.pull(
                core::slice::from_raw_parts(self.base.add(coordinates.start), coordinates.len()),
                core::slice::from_raw_parts(self.base.add(color.start), color.len()),
            )
        }
    }

    /// # Safety
    /// A complete point record must contain an initialized diameter.
    unsafe fn diameter(&self, layout: &Geometry, index: usize) -> f32 {
        if layout.kind != 2 || self.base.is_null() {
            return 0.;
        }
        let Some((coordinates, _)) = layout.fields(self.length, index) else {
            return 0.;
        };
        // SAFETY: Each complete point has a float at byte eight, directly
        // after XY. No alignment is required of the binding.
        unsafe {
            self.base
                .add(coordinates.end)
                .cast::<f32>()
                .read_unaligned()
        }
    }
}

impl Attribute {
    /// # Safety
    /// Every complete field in the borrowed buffer must be initialized.
    unsafe fn read(&self, index: usize, out: &mut [f32; 4]) -> bool {
        if self.format == 0 || self.buffer.base.is_null() {
            return false;
        }
        let elem = if self.per_vertex { index } else { 0 };
        // P097 tracks the inherited wrapping stride calculation. Preserve
        // the address comparison, then bound the actual read before borrowing.
        let offset = elem
            .wrapping_mul(self.stride as usize)
            .wrapping_add(self.offset as usize);
        if self.buffer.base.addr().checked_add(offset).is_none() {
            return false;
        }
        let format = usize::from(self.format);
        let width =
            vertex::width(format).filter(|&n| n <= self.buffer.length.saturating_sub(offset));
        let bytes = width.map_or(&[][..], |n| {
            // SAFETY: The selected format fits at this offset, in the
            // borrowed allocation. Read only the initialized field.
            unsafe { core::slice::from_raw_parts(self.buffer.base.add(offset), n) }
        });
        // A missing binding leaves the input unchanged. A present but
        // truncated or unsupported attribute gets the decoder's defaults.
        *out = vertex::attribute(format, bytes);
        width.is_some()
    }
}

impl Draw {
    /// # Safety
    /// The bound index array has count entries of the selected width.
    unsafe fn index(&self, slot: usize) -> Option<usize> {
        if slot >= self.count {
            return None;
        }
        let value = if self.indices.is_null() {
            self.start.wrapping_add(slot) as i64
        } else {
            // SAFETY: The encoder clipped count to the index buffer. Both
            // formats permit unaligned offsets here.
            let index = unsafe {
                if self.wide {
                    i64::from(self.indices.cast::<u32>().add(slot).read_unaligned())
                } else {
                    i64::from(self.indices.cast::<u16>().add(slot).read_unaligned())
                }
            };
            index.wrapping_add(self.base)
        };
        usize::try_from(value).ok()
    }

    /// # Safety
    /// The encoder lends initialized fields of complete records or attributes.
    unsafe fn pull(&self, index: usize) -> Pulled {
        if !self.records.base.is_null() {
            // SAFETY: The geometry and buffer are the selected generic binding.
            return unsafe { self.records.pull(&self.geometry, index) };
        }
        let mut position = [0.; 4];
        let mut uv0 = [0.; 4];
        let mut uv1 = [0.; 4];
        let mut color = [1.; 4];
        // SAFETY: The encoder binds up to four fields. Each read checks the
        // selected field before accessing any of its bytes.
        let valid = unsafe {
            let valid = self.attributes[0].read(index, &mut position);
            self.attributes[1].read(index, &mut uv0);
            self.attributes[2].read(index, &mut uv1);
            self.attributes[3].read(index, &mut color);
            valid
        };
        Pulled {
            position,
            texture0: [uv0[0], uv0[1]],
            texture1: [uv1[0], uv1[1]],
            color,
            valid,
        }
    }
}

/// # Safety
/// Bind the active immutable fields and clipped indices in native/projection.h.
/// Lend two exclusive output arrays for count vertices and validity bytes.
// SAFETY: Unique native/projection.h symbol. All native storage stays live.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_project(
    draw: &Draw,
    transform: &Transform,
    vertices: *mut MaybeUninit<Vertex>,
    mask: *mut u8,
) -> Batch {
    // SAFETY: The stack and heap paths both supply nonnull, disjoint output
    // buffers for all slots. Count is capped at 65536 before allocation.
    let (vertices, mask) = unsafe {
        (
            core::slice::from_raw_parts_mut(vertices, draw.count),
            core::slice::from_raw_parts_mut(mask.cast::<MaybeUninit<u8>>(), draw.count),
        )
    };
    let mut maximum = 0.0;
    for (slot, (vertex, accepted)) in vertices.iter_mut().zip(mask).enumerate() {
        accepted.write(0);
        // SAFETY: The first UV pair lies within this exclusive slot. P038
        // requires just these two floats even when the slot is rejected.
        unsafe { (&raw mut (*vertex.as_mut_ptr()).uv[0]).write([0.; 2]) };
        // SAFETY: The input contract covers all clipped indices and complete
        // fields selected by each nonnegative index.
        let Some(index) = (unsafe { draw.index(slot) }) else {
            continue;
        };
        // SAFETY: The encoder retains immutable draw inputs throughout this call.
        let input = unsafe { draw.pull(index) };
        if let Some(result) = transform.project(input, draw.tint, &mut maximum) {
            vertex.write(result);
            accepted.write(1);
        }
    }
    Batch {
        primitives: project::primitives(draw.primitive, draw.count),
        maximum,
    }
}

/// # Safety
/// Use the same projected draw and masks. Accepted slots and selected point
/// diameters are initialized. Supply a separate six-vertex output per primitive.
// SAFETY: Unique native/projection.h symbol. The encoder retains all inputs.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_expand(
    draw: &Draw,
    vertices: *const MaybeUninit<Vertex>,
    mask: *const u8,
    output: *mut MaybeUninit<[Vertex; 6]>,
) -> usize {
    let count = project::primitives(draw.primitive, draw.count);
    // SAFETY: The native caller allocated both input arrays for draw.count
    // and separate storage for count quads, only calling after success.
    let (vertices, mask, output) = unsafe {
        (
            core::slice::from_raw_parts(vertices, draw.count),
            core::slice::from_raw_parts(mask, draw.count),
            core::slice::from_raw_parts_mut(output, count),
        )
    };
    project::expand(
        draw.primitive,
        draw.count,
        |i| {
            // SAFETY: Only accepted vertices have initialized positions and UVs.
            (mask[i] != 0).then(|| unsafe { vertices[i].assume_init() })
        },
        |i| {
            if draw.geometry.kind != 2 {
                return 1.;
            }
            // SAFETY: The live index selected an accepted point. The same complete
            // record also supplies its previously unread diameter.
            unsafe {
                draw.index(i)
                    .map_or(0., |index| draw.records.diameter(&draw.geometry, index))
            }
        },
        output,
    )
}

#[cfg(test)]
mod tests;
