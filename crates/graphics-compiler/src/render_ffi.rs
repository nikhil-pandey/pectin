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
