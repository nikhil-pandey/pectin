//! Value-only interface for Metal descriptor selectors. Object inspection,
//! storage and compiler calls all finish outside this boundary.
#![allow(unsafe_code, reason = "unique native/pipeline.h exports")]

use crate::pipeline::{
    self, AirMode, Compute, Constant, DepthStencil, Link, OpenGl, Refusal, Render, Requirements,
};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<AirMode>() == 8 && align_of::<AirMode>() == 4);
    assert!(offset_of!(AirMode, level) == 0 && offset_of!(AirMode, changed) == 4);
    assert!(offset_of!(AirMode, cancel) == 5);
    assert!(size_of::<DepthStencil>() == 15 && align_of::<DepthStencil>() == 1);
    assert!(offset_of!(DepthStencil, compare) == 0 && offset_of!(DepthStencil, write) == 1);
    assert!(offset_of!(DepthStencil, stencil) == 2 && offset_of!(DepthStencil, faces) == 3);
    assert!(size_of::<Constant>() == 16 && align_of::<Constant>() == 8);
    assert!(offset_of!(Constant, mask) == 0 && offset_of!(Constant, size) == 8);
    assert!(offset_of!(Constant, word) == 12 && offset_of!(Constant, copy_bytes) == 13);
    assert!(offset_of!(Constant, raw_bytes) == 14);
    assert!(size_of::<Requirements>() == 24 && align_of::<Requirements>() == 8);
    assert!(offset_of!(Requirements, patch) == 0 && offset_of!(Requirements, views) == 8);
    assert!(offset_of!(Requirements, primary) == 16 && offset_of!(Requirements, primary_air) == 17);
    assert!(
        offset_of!(Requirements, fragment) == 18 && offset_of!(Requirements, fragment_air) == 19
    );
    assert!(
        offset_of!(Requirements, dynamic_libraries) == 20 && offset_of!(Requirements, linked) == 21
    );
    assert!(size_of::<Compute>() == 1 && size_of::<Render>() == 1);
    assert!(size_of::<Refusal>() == 1 && size_of::<Link>() == 1);
    assert!(size_of::<OpenGl>() == 8 && align_of::<OpenGl>() == 4);
    assert!(offset_of!(OpenGl, coverage) == 0 && offset_of!(OpenGl, mask) == 4);
    assert!(offset_of!(OpenGl, logic) == 5);
};

// SAFETY: Unique pipeline.h entry. Only cached preference values cross.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_air_request(environment: i32, opt_in: bool) -> i32 {
    pipeline::air_request(environment, opt_in)
}

// SAFETY: Unique pipeline.h entry. The device reads switches and cancels work
// outside this call, without invoking a callback or lending mutable storage.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_air_mode(
    requested: i32,
    limited: bool,
    disabled: bool,
    previous: i32,
) -> AirMode {
    pipeline::air_mode(requested, limited, disabled, previous)
}

// SAFETY: Unique pipeline.h entry. Only the process role and Metal options cross.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_require_archive(window_server: bool, options: usize) -> bool {
    pipeline::require_archive(window_server, options)
}

// SAFETY: Unique pipeline.h entry for a compute function's presence and class.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_compute_route(
    window_server: bool,
    function: bool,
    builtin: bool,
) -> Compute {
    pipeline::compute(window_server, function, builtin)
}

// SAFETY: Unique pipeline.h entry for the render descriptor and stage classes.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_render_route(
    window_server: bool,
    mesh: bool,
    vertex_air: bool,
    fragment_air: bool,
) -> Render {
    pipeline::render(window_server, mesh, vertex_air, fragment_air)
}

// SAFETY: Unique pipeline.h entry. Inputs are copied from descriptor and function properties.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_pipeline_check(requirements: Requirements) -> Refusal {
    requirements.check()
}

// SAFETY: Unique pipeline.h entry. The stage array remains with its native caller.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_link_function(
    named: bool,
    length: usize,
    used: u32,
    capacity: u32,
) -> Link {
    pipeline::link(named, length, used, capacity)
}

// SAFETY: Unique pipeline.h entry. The scalar OpenGL values are returned by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_opengl(
    enabled: bool,
    logic: usize,
    mask: usize,
    coverage: f32,
    invert: bool,
) -> OpenGl {
    pipeline::open_gl(enabled.then_some(logic), mask, coverage, invert)
}

// SAFETY: Unique pipeline.h entry for a Metal vertex layout stride.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_vertex_stride(stride: usize) -> u32 {
    pipeline::vertex_stride(stride)
}

// SAFETY: Unique pipeline.h entry. No descriptor or attribute storage is borrowed.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_vertex_format(format: usize, builtin: bool, buffer: usize) -> u8 {
    pipeline::vertex_format(format, builtin.then_some(buffer))
}

// SAFETY: Unique read-only pipeline.h data symbol. Its layout is checked above.
#[unsafe(no_mangle)]
static pectin_metal_draw_defaults: DepthStencil = DepthStencil::DRAW;

// SAFETY: Unique pipeline.h entry. Both stencil faces are copied by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_depth_stencil(
    input: DepthStencil,
    descriptor: bool,
    faces: u8,
) -> DepthStencil {
    input.configure(descriptor, faces)
}

// SAFETY: Unique pipeline.h entry. The device owns the constant bytes and array.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_constant(data_type: usize, index: i32) -> Constant {
    pipeline::constant(data_type, index)
}
