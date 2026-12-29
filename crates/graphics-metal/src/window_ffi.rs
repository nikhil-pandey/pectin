//! The WindowServer encoder lends its decoded state until the planner returns.
//! Invalid vertices need not have initialized coordinates.
#![allow(
    unsafe_code,
    reason = "native/window.h exports and selected vertex coordinates"
)]

use crate::fragment::{Configuration, Stage};
use crate::window::{self, Bindings, InitialRaster, Plan, Raster, Reads, Target};
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Target>() == 152 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, size) == 0 && offset_of!(Target, pitch) == 8);
    assert!(offset_of!(Target, length) == 16 && offset_of!(Target, pixel_bytes) == 24);
    assert!(offset_of!(Target, format) == 32 && offset_of!(Target, viewport) == 40);
    assert!(offset_of!(Target, scissor) == 72 && offset_of!(Target, blending) == 104);
    assert!(offset_of!(Target, state) == 108 && offset_of!(Target, has_scissor) == 114);
    assert!(offset_of!(Target, unbounded) == 115 && offset_of!(Target, vertex) == 116);
    assert!(offset_of!(Target, fragment) == 120 && offset_of!(Target, operation) == 124);
    assert!(offset_of!(Target, input) == 128 && offset_of!(Target, texture) == 136);
    assert!(offset_of!(Target, blend) == 140 && offset_of!(Target, glass_tint) == 144);
    assert!(size_of::<InitialRaster>() == 48 && align_of::<InitialRaster>() == 4);
    assert!(offset_of!(InitialRaster, size) == 0 && offset_of!(InitialRaster, clip) == 8);
    assert!(offset_of!(InitialRaster, blending) == 24 && offset_of!(InitialRaster, state) == 28);
    assert!(
        offset_of!(InitialRaster, unbounded) == 34 && offset_of!(InitialRaster, uniforms) == 35
    );
    assert!(
        offset_of!(InitialRaster, texture_slots) == 43 && offset_of!(InitialRaster, quartz) == 45
    );
    assert!(size_of::<Raster>() == 36 && align_of::<Raster>() == 4);
    assert!(offset_of!(Raster, fragment) == 0 && offset_of!(Raster, operation) == 4);
    assert!(offset_of!(Raster, input) == 8 && offset_of!(Raster, texture) == 16);
    assert!(offset_of!(Raster, blend) == 20 && offset_of!(Raster, state) == 24);
    assert!(offset_of!(Raster, blending) == 30 && offset_of!(Raster, plus_darker) == 31);
    assert!(offset_of!(Raster, unbounded) == 32);
    assert!(size_of::<Reads>() == 16 && align_of::<Reads>() == 4);
    assert!(offset_of!(Reads, blend) == 0 && offset_of!(Reads, destination) == 4);
    assert!(offset_of!(Reads, sdf) == 5 && offset_of!(Reads, float_out) == 6);
    assert!(offset_of!(Reads, texture) == 7 && offset_of!(Reads, sampling) == 9);
    assert!(size_of::<Configuration>() == 32 && align_of::<Configuration>() == 8);
    assert!(offset_of!(Configuration, texture) == 0 && offset_of!(Configuration, blend) == 1);
    assert!(offset_of!(Configuration, count) == 2 && offset_of!(Configuration, images) == 3);
    assert!(offset_of!(Configuration, pipeline_blend) == 5);
    assert!(
        offset_of!(Configuration, ignore_color) == 6 && offset_of!(Configuration, configured) == 7
    );
    assert!(
        offset_of!(Configuration, half_source) == 8 && offset_of!(Configuration, half_target) == 9
    );
    assert!(offset_of!(Configuration, float_output) == 10);
    assert!(offset_of!(Configuration, matrix_available) == 11);
    assert!(offset_of!(Configuration, mapped_size) == 16);
    assert!(size_of::<Stage>() == 56 && align_of::<Stage>() == 4);
    assert!(offset_of!(Stage, raster) == 0 && offset_of!(Stage, reads) == 36);
    assert!(offset_of!(Stage, ignore_color) == 52 && offset_of!(Stage, missing_matrix) == 53);
    assert!(size_of::<Bindings>() == 68 && align_of::<Bindings>() == 4);
    assert!(offset_of!(Bindings, size) == 0 && offset_of!(Bindings, table_size) == 8);
    assert!(offset_of!(Bindings, taps) == 16 && offset_of!(Bindings, weights) == 20);
    assert!(offset_of!(Bindings, gain) == 52 && offset_of!(Bindings, has) == 56);
    assert!(offset_of!(Bindings, program) == 58 && offset_of!(Bindings, alpha_only) == 60);
    assert!(offset_of!(Bindings, table) == 61 && offset_of!(Bindings, uniform_weight) == 62);
    assert!(offset_of!(Bindings, gain_valid) == 63 && offset_of!(Bindings, sdf) == 64);
    assert!(offset_of!(Bindings, float_out) == 65 && offset_of!(Bindings, hdr) == 66);
    assert!(offset_of!(Bindings, mask) == 67);
    assert!(size_of::<Plan>() == 52 && align_of::<Plan>() == 4);
    assert!(offset_of!(Plan, detail) == 0 && offset_of!(Plan, gain) == 4);
    assert!(offset_of!(Plan, weights) == 8 && offset_of!(Plan, reason) == 40);
    assert!(offset_of!(Plan, operation) == 41 && offset_of!(Plan, input) == 42);
    assert!(offset_of!(Plan, texture) == 44 && offset_of!(Plan, blend) == 45);
    assert!(offset_of!(Plan, mask) == 46 && offset_of!(Plan, unbounded) == 47);
    assert!(offset_of!(Plan, used) == 48 && offset_of!(Plan, raw_half) == 50);
};

// SAFETY: The native encoder passes only copied target and pipeline fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_window_begin(target: Target) -> InitialRaster {
    target.initial_raster()
}

// SAFETY: The caller supplies the copied scalar fields of an initialized raster.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_window_fragment(raster: Raster, config: Configuration) -> Stage {
    config.stage(raster)
}

// SAFETY: The encoder copies both records after resolving available textures.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_window_plan(
    raster: Raster,
    bindings: Bindings,
    primitive: usize,
) -> Plan {
    raster.plan(&bindings, primitive)
}

/// # Safety
/// Lend count consecutive RvVert records and, when non-null, count valid
/// bytes. Each selected record has an initialized x and y. No mutation is
/// allowed during the call. The remaining eight floats are never read.
// SAFETY: The native adapter checks RvVert size, alignment and both offsets.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_window_area(
    vertices: *const [f32; 10],
    valid: *const u8,
    count: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> u64 {
    let positions = (0..count).filter_map(|index| {
        // SAFETY: A non-null mask provides one byte for every record.
        if !valid.is_null() && unsafe { *valid.add(index) } == 0 {
            return None;
        }
        // SAFETY: This selected record starts with two initialized floats.
        Some(unsafe { *vertices.add(index).cast::<[f32; 2]>() })
    });
    window::area(positions, [x0, y0, x1, y1])
}
