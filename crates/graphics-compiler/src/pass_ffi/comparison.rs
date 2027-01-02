//! Scripted draw callbacks and single-operation render queries.

use crate::render::{self, Color, DrawTarget, MetalStencil, raster};
use core::ffi::c_void;

// SAFETY: Unique value-only implementation of pectin_render_target.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_target(color: Color, format: u32, software: bool) -> DrawTarget {
    color.target(format, software)
}

/// # Safety
/// Lend the six aligned, initialized, immutable viewport doubles for this call.
// SAFETY: Sole export matching pectin_render_viewport in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_viewport(
    viewport: &[f64; 6],
    enabled: bool,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> raster::Viewport {
    raster::viewport(*viewport, enabled, [x, y, width, height])
}

// SAFETY: Sole value-only implementation of pectin_render_depth_stencil.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_depth_stencil(
    has_depth: bool,
    has_stencil: bool,
    compare: u8,
    write: bool,
    bounds: bool,
    stencil: bool,
    bias: f32,
    slope: f32,
) -> raster::DepthStencil {
    raster::depth_stencil(
        has_depth,
        has_stencil,
        compare,
        write,
        bounds,
        stencil,
        [bias, slope],
    )
}

// SAFETY: Sole value-only implementation of pectin_render_stencil_faces.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_stencil_faces(
    front: MetalStencil,
    back: MetalStencil,
    front_ref: u32,
    back_ref: u32,
) -> raster::StencilFaces {
    raster::stencil_faces(front, back, front_ref, back_ref)
}

// SAFETY: Sole value-only implementation of pectin_render_raster.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_raster(
    cull: u8,
    winding: u8,
    last: bool,
    fill: u8,
    index_type: u8,
) -> raster::Raster {
    raster::raster(cull, winding, last, fill, index_type)
}

/// # Safety
/// Supply the immutable descriptors required by bind_vertices and keep
/// the synchronous recording callback and its context live throughout.
// SAFETY: Comparison-only vertex binding entry in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bind_vertices(
    count: u32,
    indices: &[u8; 16],
    layouts: &[core::mem::MaybeUninit<super::VertexLayout>; super::BUFFERS],
    buffers: &[core::mem::MaybeUninit<super::Buffer>; super::BUFFERS],
    context: *mut c_void,
    perform: unsafe extern "C" fn(*mut c_void, u8, u8, u32, bool) -> bool,
) -> super::VertexSlots {
    // SAFETY: The descriptors stay immutable while the callback updates
    // its separate trace. The fixture observes only the presence of bytes.
    unsafe {
        super::bind_vertices(
            count,
            indices,
            layouts,
            buffers,
            |buffer, slot, stride, bytes| perform(context, buffer, slot, stride, bytes != 0),
        )
    }
}

/// # Safety
/// mfcs_render.h requires synchronous callbacks on the calling thread.
/// Keep the native draw context, pipeline, pass and active bindings live
/// throughout, including compiler waits and job splits. The budget callback
/// must return the current variant's valid unit count and initialized counts.
// SAFETY: Comparison-only entry for the scripted callback sequence.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_draw_batch(
    batch: render::draw::Batch,
    context: *mut c_void,
    stencil: unsafe extern "C" fn(*mut c_void, render::StencilStep),
    perform: unsafe extern "C" fn(*mut c_void, render::draw::Step, u32) -> u32,
    budget: unsafe extern "C" fn(*mut c_void) -> render::draw::Budget,
) -> bool {
    batch.run(
        // SAFETY: Called only for active stencil output, before a subdraw.
        |step| unsafe { stencil(context, step) },
        // SAFETY: Steps are serial. Rust never borrows any native resources.
        |step, arg| unsafe { perform(context, step, arg) },
        // SAFETY: Only called with a bound draw and the compiler lock held.
        || unsafe { budget(context) },
        |error| {
            use render::draw::Error::*;
            let code = match error {
                Stencil => 0,
                Format => 1,
                Samples { .. } => 2,
                Targets { .. } => 3,
                DrawSize => 4,
                Buffers(_) => 5,
                Encoding => 6,
                Parameters => 7,
                Upload => 8,
                Wrap => 9,
                Index => 10,
                VertexFull | VertexUnbound(_) | TextureChanged(_) => {
                    unreachable!("scripted draws supply their own binding steps")
                }
            };
            // SAFETY: Preserve the scripted report at the point of rejection.
            unsafe { perform(context, render::draw::Step::Report, code) };
        },
    )
}
