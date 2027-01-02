//! Mesh input and recording from graphics/metal/encoder/mesh.h and
//! native/fixed_geometry.h at 736a5f36. Copyright (c) 2026 cam396.
//! See third_party/licenses/cam396.txt.
use super::{Draw, Inputs, Pass, Renderer, commands};
use crate::fixed_draw::{Layout, Stream};
use crate::fixed_geometry::{self, Mesh, MeshInput, Quad, QuadVertices, Stage};
use core::{
    mem::{MaybeUninit, offset_of},
    slice,
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Span {
    pub(super) data: *const u8,
    pub(super) bytes: usize,
    pub(super) offset: usize,
}

layout!(MeshInput, 180, 4, constants = 0, has_uv = 176);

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

impl Pass {
    pub(super) fn reference(&mut self, handle: u32) {
        self.dependency_count =
            fixed_geometry::reference(&mut self.dependencies, self.dependency_count, handle);
    }
}

impl Renderer {
    fn vertex_stream(&self) -> Stream {
        Stream {
            size: self.vertices.size,
            base: self.vertices.address,
            used: self.pass.vertex_bytes,
        }
    }
}

/// # Safety
/// A non-null source must cover the first 176 bytes when available, or
/// the first 80 for the compact form. Unused app words may be uninitialized.
pub(super) unsafe fn mesh_input(source: *const u8, length: usize) -> MeshInput {
    if source.is_null() || length < 80 {
        return MeshInput::compact(None);
    }
    // SAFETY: Metal permits arbitrary byte offsets. Copy the selected
    // block without interpreting it as floating-point or integer values.
    unsafe {
        if length >= 176 {
            MeshInput {
                constants: source.cast::<[MaybeUninit<u32>; 44]>().read_unaligned(),
                has_uv: true,
            }
        } else {
            MeshInput::compact(Some(
                source.cast::<[MaybeUninit<u32>; 20]>().read_unaligned(),
            ))
        }
    }
}

/// # Safety
/// The active renderer owns its vertex and command mappings. Keep all
/// constants read by the selected quad program initialized through the draw.
pub(super) unsafe fn draw_quad(
    ctx: *mut Renderer,
    pipe: i32,
    quad: Quad,
    bindings: Inputs,
    handle: u32,
    blend: i32,
) -> bool {
    // SAFETY: A supplied renderer has an initialized pass status.
    if ctx.is_null() || !unsafe { (*ctx).pass.active } {
        return false;
    }
    // SAFETY: This active pass owns its stream cursors and mappings.
    let ctx = unsafe { &mut *ctx };
    let mut stream = ctx.vertex_stream();
    let block = stream.vertices(6, Layout::QUAD.stride as usize);
    ctx.pass.vertex_bytes = stream.used;
    if !block.valid || ctx.vertices.cpu.is_null() {
        return false;
    }
    let vertices = quad.vertices(ctx.pass.target.width, ctx.pass.target.height);
    // SAFETY: The reservation covers six complete vertices.
    unsafe {
        ctx.vertices
            .cpu
            .add(block.start as usize)
            .cast::<QuadVertices>()
            .write_unaligned(vertices);
    }
    ctx.pass.reference(handle);
    let draw = Draw {
        pipe,
        layout: &Layout::QUAD,
        vertex: block.address,
        count: 6,
        limit: 6,
        bindings,
        blend,
        ..Draw::default()
    };
    // SAFETY: The selected program borrows the retained input constants
    // and the renderer owns the six newly written vertices.
    unsafe { commands::draw(ctx, draw) != 0 }
}

/// # Safety
/// Retain the disjoint vertex and index spans and exclusive vertex mapping.
/// Initialize selected indices and supply a separate writable address word.
pub(super) unsafe fn stage_mesh(
    ctx: &mut Renderer,
    vertices: Span,
    mesh: Mesh,
    indices: Span,
    address: *mut u32,
) -> Stage {
    let mut stream = ctx.vertex_stream();
    let cpu = ctx.vertices.cpu;
    let stage = mesh.stage(&mut stream, |block, bytes| {
        // SAFETY: The encoder publishes this separate address word even
        // when the subsequent source validation fails.
        unsafe { address.write(block.address) };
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
    });
    ctx.pass.vertex_bytes = stream.used;
    stage
}

/// # Safety
/// Retain the source for the full or compact block required by mesh_input.
// SAFETY: Sole application constant entry declared by native/fixed_geometry.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_mesh_input(source: *const u8, length: usize) -> MeshInput {
    // SAFETY: The device borrows the app's inline bytes or buffer range.
    unsafe { mesh_input(source, length) }
}

/// # Safety
/// Supply an exclusive renderer with an initialized pass record.
// SAFETY: Sole dependency entry declared by native/fixed_geometry.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_reference(ctx: &mut Renderer, handle: u32) {
    ctx.pass.reference(handle);
}

/// # Safety
/// Retain the mappings, active renderer and bindings required by draw_quad.
// SAFETY: Sole quad entry declared by native/fixed_geometry.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_quad(
    ctx: *mut Renderer,
    pipe: i32,
    quad: Quad,
    bindings: Inputs,
    handle: u32,
    blend: i32,
) -> bool {
    // SAFETY: The renderer owns its mappings and lends the selected inputs.
    unsafe { draw_quad(ctx, pipe, quad, bindings, handle, blend) }
}

/// # Safety
/// Supply the retained spans, mapping and address word required by stage_mesh.
// SAFETY: Sole staging entry declared by native/fixed_geometry.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_stage_mesh(
    ctx: &mut Renderer,
    vertices: Span,
    with_uv: bool,
    first: usize,
    count: usize,
    indices: Span,
    index_width: u32,
    address: *mut u32,
) -> Stage {
    let mesh = Mesh {
        first,
        count,
        index_width,
        with_uv,
    };
    // SAFETY: The retained app spans are disjoint from the staging mapping.
    unsafe { stage_mesh(ctx, vertices, mesh, indices, address) }
}

/// # Safety
/// Retain the exclusive renderer, mesh vertices and initialized words
/// selected by the mesh program until the call returns.
// SAFETY: Sole mesh draw entry declared by native/fixed_geometry.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw_mesh(
    ctx: *mut Renderer,
    address: u32,
    first: u32,
    count: u32,
    constants: *const u32,
    texture: u32,
    handle: u32,
    cull: bool,
) {
    let plan = fixed_geometry::mesh_draw(address, first, count, texture);
    if !plan.valid {
        return;
    }
    // SAFETY: The device retains the pass for every valid mesh. A
    // dependency stays recorded even if command allocation fails later.
    let ctx = unsafe { &mut *ctx };
    ctx.pass.reference(handle);
    let draw = Draw {
        pipe: if plan.textured { 7 } else { 6 },
        layout: &Layout::MESH,
        vertex: address,
        first,
        count,
        limit: plan.limit,
        bindings: Inputs {
            constants,
            storage: [texture, 0, 0],
        },
        cull,
        depth: true,
        write_depth: true,
        ..Draw::default()
    };
    // SAFETY: The mesh and texture remain live through the pass and
    // the selected constants remain readable through record creation.
    unsafe { commands::draw(ctx, draw) };
}
