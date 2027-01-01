//! Native mapped streams and application buffer views for fixed_geometry.h.
#![allow(
    unsafe_code,
    reason = "native/fixed_geometry.h exports and borrowed geometry storage"
)]

use crate::fixed_draw::{Allocation, Layout, Stream};
use crate::fixed_geometry::{self, DEPENDENCIES, Mesh, MeshDraw, Quad, QuadVertices, Stage};
use core::{
    mem::{MaybeUninit, offset_of},
    slice,
};

#[repr(C)]
struct Span {
    data: *const u8,
    bytes: usize,
    offset: usize,
}

const _: () = {
    assert!(size_of::<Quad>() == 48 && align_of::<Quad>() == 4);
    assert!(offset_of!(Quad, x) == 0 && offset_of!(Quad, y) == 4);
    assert!(offset_of!(Quad, width) == 8 && offset_of!(Quad, height) == 12);
    assert!(offset_of!(Quad, u0) == 16 && offset_of!(Quad, v0) == 20);
    assert!(offset_of!(Quad, u1) == 24 && offset_of!(Quad, v1) == 28);
    assert!(offset_of!(Quad, rgba) == 32);
    assert!(size_of::<QuadVertices>() == 6 * Layout::QUAD.stride as usize);
    assert!(size_of::<Span>() == 24 && align_of::<Span>() == 8);
    assert!(offset_of!(Span, data) == 0 && offset_of!(Span, bytes) == 8);
    assert!(offset_of!(Span, offset) == 16);
    assert!(size_of::<Stage>() == 4);
    assert!(size_of::<Mesh>() == 24 && align_of::<Mesh>() == 8);
    assert!(offset_of!(Mesh, first) == 0 && offset_of!(Mesh, count) == 8);
    assert!(offset_of!(Mesh, index_width) == 16 && offset_of!(Mesh, with_uv) == 20);
    assert!(size_of::<MeshDraw>() == 8 && align_of::<MeshDraw>() == 4);
    assert!(offset_of!(MeshDraw, limit) == 0 && offset_of!(MeshDraw, valid) == 4);
    assert!(offset_of!(MeshDraw, textured) == 5);
};

impl Span {
    /// # Safety
    /// A non-null pointer must cover the advertised vertex allocation and
    /// remain readable and disjoint from the staging stream for the borrow.
    unsafe fn vertices(&self) -> &[MaybeUninit<u8>] {
        if self.data.is_null() || self.bytes > isize::MAX as usize || self.offset >= self.bytes {
            return &[];
        }
        // SAFETY: The offset lies inside the buffer. Padding and uninitialized
        // vertex attributes are copied as opaque bytes.
        unsafe {
            slice::from_raw_parts(self.data.add(self.offset).cast(), self.bytes - self.offset)
        }
    }

    /// # Safety
    /// Lend readable initialized index elements for the selected draw.
    unsafe fn index(&self, i: usize, width: u32) -> Option<usize> {
        let offset = self.offset.checked_add(i.checked_mul(width as usize)?)?;
        let end = offset.checked_add(width as usize)?;
        if self.data.is_null() || end > self.bytes || end > isize::MAX as usize {
            return None;
        }
        // SAFETY: The entire element lies in the retained buffer. A Metal
        // buffer offset need not be aligned to the index width.
        unsafe {
            let element = self.data.add(offset);
            match width {
                2 => Some(element.cast::<u16>().read_unaligned() as usize),
                4 => Some(element.cast::<u32>().read_unaligned() as usize),
                _ => None,
            }
        }
    }
}

/// # Safety
/// Lend the exclusive initialized dependency array of the current render pass.
// SAFETY: Sole native/fixed_geometry.h dependency entry. No handle is retained.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_reference(
    handles: &mut [u32; DEPENDENCIES],
    count: u32,
    handle: u32,
) -> u32 {
    fixed_geometry::reference(handles, count, handle)
}

/// # Safety
/// Lend the exclusive initialized vertex cursor and its writable mapping.
// SAFETY: Sole native/fixed_geometry.h quad entry. The native renderer owns the allocation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_quad(
    stream: &mut Stream,
    cpu: *mut u8,
    quad: Quad,
    width: usize,
    height: usize,
) -> Allocation {
    let block = stream.vertices(6, Layout::QUAD.stride as usize);
    if !block.valid || cpu.is_null() {
        return Allocation::default();
    }
    let vertices = quad.vertices(width, height);
    // SAFETY: Six complete vertices fit at the checked start in the exclusive mapping.
    unsafe {
        cpu.add(block.start as usize)
            .cast::<QuadVertices>()
            .write_unaligned(vertices)
    };
    block
}

/// # Safety
/// Supply the exclusive stream cursor, writable mapping and separate address
/// word. Retain the disjoint vertex and index inputs for the call. Only the
/// selected complete index elements must be initialized.
// SAFETY: Sole native/fixed_geometry.h mesh expansion entry. No storage escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_stage(
    stream: &mut Stream,
    cpu: *mut u8,
    mesh: Mesh,
    vertices: Span,
    indices: Span,
    address: &mut MaybeUninit<u32>,
) -> Stage {
    mesh.stage(stream, |block, bytes| {
        // The encoder publishes the address before it validates the source.
        address.write(block.address);
        if cpu.is_null() {
            return Stage::NoSpace;
        }
        // SAFETY: The reservation proves the offset and byte count fit in
        // the exclusive stream. Copying never reads the destination.
        let output =
            unsafe { slice::from_raw_parts_mut(cpu.add(block.start as usize).cast(), bytes) };
        // SAFETY: The encoder retains both inputs until staging completes.
        let source = unsafe { vertices.vertices() };
        let copied = mesh.copy(source, output, |i| {
            // SAFETY: Only the selected complete element is read.
            unsafe { indices.index(i, mesh.index_width) }
        });
        if copied.is_some() {
            Stage::Staged
        } else {
            Stage::Invalid
        }
    })
}

// SAFETY: Sole native/fixed_geometry.h mesh selection entry. All inputs are copied.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_fixed_mesh(
    address: u32,
    first: u32,
    count: u32,
    texture: u32,
) -> MeshDraw {
    fixed_geometry::mesh_draw(address, first, count, texture)
}

/// # Safety
/// Lend the exclusive initialized vertex cursor of the fixed pipeline fixture.
// SAFETY: Only tests/pi/fixed.c allocates vertex space without staging it.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fixed_vertices(
    stream: &mut Stream,
    count: usize,
    stride: usize,
) -> Allocation {
    stream.vertices(count, stride)
}
