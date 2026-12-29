//! Synthetic geometry and single-operation queries for the host comparisons.

use super::{Descriptor, Surface, Textures, begin_pass, compute_params, params, render_params};
use crate::pass::{Attachment, Diagnostic, Formats, Pass, Target, Texture};
use crate::render::{self, Color, DrawTarget, MetalStencil, raster};
use crate::resources;
use core::ffi::c_void;
use core::mem::offset_of;

// SAFETY: Sole scalar implementation declared in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_partial_clip(
    width: u32,
    height: u32,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> bool {
    resources::partial_clip(width, height, x0, y0, x1, y1)
}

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

// SAFETY: Value-only byte-count query for the parameter fixture.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_param_bytes(mask: u32) -> u32 {
    super::render_param_bytes(mask)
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
    )
}

#[repr(C)]
pub(super) struct FormatTable {
    cpp: extern "C" fn(u32) -> u32,
    resolvable: extern "C" fn(u32) -> bool,
    uif_size: extern "C" fn(u32, u32, u32) -> u32,
}

const _: () = {
    assert!(size_of::<FormatTable>() == 24 && align_of::<FormatTable>() == 8);
    assert!(offset_of!(FormatTable, cpp) == 0);
    assert!(offset_of!(FormatTable, resolvable) == 8);
    assert!(offset_of!(FormatTable, uif_size) == 16);
};

impl Formats for FormatTable {
    fn cpp(&self, format: u32) -> u32 {
        (self.cpp)(format)
    }

    fn resolvable(&self, format: u32) -> bool {
        (self.resolvable)(format)
    }

    fn uif_size(&self, width: u32, height: u32, format: u32) -> u32 {
        (self.uif_size)(width, height, format)
    }
}

// SAFETY: Unique implementation of pectin_pass_plan, with scalar inputs.
#[unsafe(no_mangle)]
extern "C" fn pectin_pass_plan(
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
    depth: u32,
    stencil: u32,
) -> Pass {
    Pass::new(width, height, samples, layers, depth, stencil)
}

/// # Safety
/// Lend the immutable, initialized attachment and its unmodified target
/// returned by one of the three attachment queries, aligned for the call.
// SAFETY: Unique implementation of pectin_pass_diagnostic in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_diagnostic(
    target: &Target,
    attachment: &Attachment,
    index: u32,
) -> Diagnostic {
    target.diagnostic(attachment, index)
}

/// # Safety
/// Lend aligned, initialized, immutable records for the call. The pass must
/// come from pectin_pass_plan. The three format queries must be live
/// non-null, non-unwinding mfv3d.h functions with the declared scalar ABI.
// SAFETY: Unique implementation of pectin_pass_color in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_color(
    formats: &FormatTable,
    pass: &Pass,
    attachment: &Attachment,
    index: u32,
) -> Target {
    attachment.color(pass, index, formats)
}

/// # Safety
/// The same borrow and callback requirements as pectin_pass_color apply.
/// Supply the native format returned for this attachment's color target.
// SAFETY: Unique implementation of pectin_pass_resolve in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_resolve(
    formats: &FormatTable,
    pass: &Pass,
    attachment: &Attachment,
    format: u8,
) -> Target {
    attachment.resolve(pass, format, formats)
}

/// # Safety
/// The same borrow and callback requirements as pectin_pass_color apply.
// SAFETY: Unique implementation of pectin_pass_depth_stencil in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_depth_stencil(
    formats: &FormatTable,
    pass: &Pass,
    attachment: &Attachment,
    stencil: bool,
) -> Target {
    attachment.depth_stencil(pass, stencil, formats)
}

/// # Safety
/// Supply a fully initialized, immutable descriptor and format table as for
/// pectin_pass_color. The synchronous, non-unwinding callbacks own a live
/// native context. They must not retain references to plans or targets.
/// Successful allocation takes the compiler lock for all remaining steps.
/// The caller frees a partial pass on failure and releases the lock on return.
// SAFETY: Sole implementation of pectin_test_begin_pass in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_begin_pass(
    formats: &FormatTable,
    descriptor: &Descriptor,
    context: *mut c_void,
    allocate: unsafe extern "C" fn(*mut c_void, &Pass) -> bool,
    bind: unsafe extern "C" fn(*mut c_void, Surface, u32, &Attachment, &Target) -> bool,
    pool: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    retire: unsafe extern "C" fn(*mut c_void) -> bool,
    start: unsafe extern "C" fn(*mut c_void, bool) -> bool,
) -> Diagnostic {
    // SAFETY: The fixture supplies the matching format queries and pass callbacks.
    unsafe {
        begin_pass(
            formats, descriptor, context, allocate, bind, pool, retire, start,
        )
    }
}

/// # Safety
/// Lend the immutable, initialized format callbacks described by pectin_pass_color.
// SAFETY: Unique implementation of pectin_test_pass_pitch in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_pass_pitch(
    formats: &FormatTable,
    width: u32,
    height: u32,
    combined: bool,
) -> u32 {
    formats.stencil_pitch(width, height, combined)
}

/// # Safety
/// Lend the immutable, initialized format callbacks described by pectin_pass_color.
/// Supply a native depth or stencil format supported by the UIF size query.
// SAFETY: Unique implementation of pectin_pass_scratch in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pass_scratch(
    formats: &FormatTable,
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
    format: u8,
) -> Target {
    formats.scratch(width, height, samples, layers, format)
}

/// # Safety
/// The texture descriptor must be live, initialized, aligned and immutable
/// for the call. None of the described GPU memory is accessed.
// SAFETY: Unique implementation of pectin_test_texture_span in mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_texture_span(texture: &Texture, block_height: u32) -> u32 {
    texture.byte_span(block_height)
}

type Pitch = unsafe extern "C" fn(*const Texture) -> u32;

/// # Safety
/// Supply a zeroed, exclusive parameter block and an immutable grid and
/// binding table. Each selected slot must be initialized. The pitch query
/// is synchronous, read-only, non-unwinding and retains no pointers.
// SAFETY: Unique implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_compute_params(
    words: &mut [u32; params::COMPUTE_WORDS],
    grid: &[u32; 3],
    width: u32,
    height: u32,
    mask: u32,
    textures: &Textures,
    pitch: Pitch,
) {
    // SAFETY: The fixture lends the same slots with its own synchronous query.
    unsafe {
        compute_params(words, grid, width, height, mask, textures, |texture| {
            pitch(texture)
        })
    }
}

/// # Safety
/// Lend an exclusive, aligned block of pectin_render_param_bytes(mask)
/// zeroed bytes. All immutable slots must provide width, height, layers,
/// pixel format and either raster pitch or stencil layout inputs.
/// Masked slots also supply a handle and, if bound, a complete descriptor. The pitch query must be
/// synchronous, read-only and non-unwinding, retaining no pointers.
// SAFETY: Sole implementation matching mfcs_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_render_params(
    words: *mut u32,
    base_vertex: i32,
    mask: u32,
    vs: &Textures,
    fs: &Textures,
    pitch: Pitch,
) {
    // SAFETY: The fixture lends the same slots with its own synchronous query.
    unsafe { render_params(words, base_vertex, mask, vs, fs, |texture| pitch(texture)) }
}
