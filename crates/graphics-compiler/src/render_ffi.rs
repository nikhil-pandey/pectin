//! C exports for graphics/compiler/mfcs_render.h.
#![allow(unsafe_code, reason = "C exports for the native Metal render pipeline")]

use crate::render::{
    self, Blend, BlendMode, Color, DrawTarget, MetalStencil, Primitive, ShaderIo, Stencil,
    VertexBinding, VertexFormat, VertexLayout,
};

// SAFETY: Unique value-only implementation of pectin_render_vertex_format.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_vertex_format(metal: u8) -> VertexFormat {
    render::vertex_format(metal)
}

// SAFETY: Unique value-only implementation of pectin_render_binding.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_binding(
    previous: VertexBinding,
    buffer: u8,
    layout: VertexLayout,
    dynamic_stride: u32,
) -> VertexBinding {
    previous.bind(buffer, layout, dynamic_stride)
}

// SAFETY: Unique value-only implementation of pectin_render_blend_mode.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_blend_mode(
    color: Color,
    format: u32,
    index: u8,
    msaa: bool,
    alpha_to_one: bool,
    blendable: bool,
) -> BlendMode {
    color.mode(format, index, msaa, alpha_to_one, blendable)
}

// SAFETY: Unique value-only implementation of pectin_render_shader_blend.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_shader_blend(color: Color) -> Blend {
    color.shader()
}

// SAFETY: Unique value-only implementation of pectin_render_target.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_target(color: Color, format: u32, software: bool) -> DrawTarget {
    color.target(format, software)
}

// SAFETY: Unique value-only implementation of the existing native blend-factor helper.
#[unsafe(no_mangle)]
extern "C" fn rp_target_blend_factor(format: u32, factor: u8) -> u8 {
    render::target_factor(format, factor)
}

// SAFETY: Unique value-only implementation of pectin_render_predict.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_predict(io: ShaderIo, topology: u8) -> Primitive {
    io.predict(topology)
}

// SAFETY: Unique value-only implementation of pectin_render_primitive.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_primitive(
    io: ShaderIo,
    metal: u8,
    vertex_only: bool,
    fill: u8,
    flip: bool,
    restart: u8,
) -> Primitive {
    io.primitive(metal, vertex_only, fill, flip, restart)
}

// SAFETY: Unique value-only implementation of pectin_render_stencil.
#[unsafe(no_mangle)]
extern "C" fn pectin_render_stencil(face: MetalStencil, reference: u32) -> Stencil {
    face.face(reference)
}

/// # Safety
/// The caller must keep the uploaded buffers and context live during the call.
/// The callback must accept indices below n and return initialized coordinates
/// (w = 0 on failure) without unwinding or retaining the context.
// SAFETY: Unique export matching mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_coverage(
    matrix: render::Transform,
    width: u32,
    height: u32,
    n: u32,
    strip: bool,
    context: *const core::ffi::c_void,
    read: unsafe extern "C" fn(*const core::ffi::c_void, u32) -> render::Position,
) -> render::Coverage {
    render::coverage(matrix, width, height, n, strip, |i| {
        // SAFETY: For i < n the stack context and retained uploads are live until read returns.
        unsafe { read(context, i) }
    })
    .unwrap_or(render::Coverage {
        rects: [[0; 4]; 64],
        count: 0,
    })
}

use crate::specialization::{self, Fields, Key, MAX_FIELDS, Wanted};

/// # Safety
/// Pass an initialized 128-field array and a separate initialized count.
/// The translator must have exclusive access to both until return.
// SAFETY: The sole translator owns the zero-initialized pipeline arrays and count until publication.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_record(
    fields: &mut Fields,
    count: &mut u32,
    buffer: u64,
    base: u64,
    bytes: u32,
    components: u8,
) {
    specialization::record(fields, count, buffer, base, bytes, components)
}

/// # Safety
/// Keep all 128 fields and the 32-byte key initialized, live and immutable until return.
// SAFETY: Published fields and the compile key remain immutable during the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_known(
    fields: &Fields,
    count: u32,
    key: &Key,
    buffer: u64,
    offset: u64,
    bytes: u32,
) -> u8 {
    specialization::known(fields, count, key, buffer, offset, bytes)
}

/// # Safety
/// Keep the 128 fields and 128 words initialized and immutable. Provide exclusive
/// access to a separate initialized 32-byte key until return.
// SAFETY: The draw owns the key separately from the initialized scratch words and published fields.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_pack(
    fields: &Fields,
    count: u32,
    words: &[u32; MAX_FIELDS],
    key: &mut Key,
) -> bool {
    specialization::pack(fields, count, words, key)
}

/// # Safety
/// Hold the pipeline lock for exclusive access to the eight initialized entries
/// and separate version count. Keep the disjoint 32-byte key initialized and immutable.
// SAFETY: The pipeline lock protects the version count and history. The draw owns the key.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_want(
    wanted: &mut [Wanted; 8],
    versions: &mut u32,
    key: &Key,
) -> bool {
    specialization::want(wanted, versions, key)
}
