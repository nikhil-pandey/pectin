//! The WindowServer encoder lends its decoded state until the planner returns.
//! Invalid vertices need not have initialized coordinates.
#![allow(
    unsafe_code,
    reason = "native/window.h exports and selected vertex coordinates"
)]

use crate::window::{self, Bindings, Plan, Raster, Reads};
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Raster>() == 36 && align_of::<Raster>() == 4);
    assert!(offset_of!(Raster, fragment) == 0 && offset_of!(Raster, operation) == 4);
    assert!(offset_of!(Raster, input) == 8 && offset_of!(Raster, texture) == 16);
    assert!(offset_of!(Raster, blend) == 20 && offset_of!(Raster, state) == 24);
    assert!(offset_of!(Raster, blending) == 30 && offset_of!(Raster, plus_darker) == 31);
    assert!(offset_of!(Raster, unbounded) == 32);
    assert!(size_of::<Reads>() == 12 && align_of::<Reads>() == 4);
    assert!(offset_of!(Reads, blend) == 0 && offset_of!(Reads, destination) == 4);
    assert!(offset_of!(Reads, sdf) == 5 && offset_of!(Reads, float_out) == 6);
    assert!(offset_of!(Reads, texture) == 7);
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

// SAFETY: Sole native/window.h entry for a copied pixel format and usage.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_window_format(pixel: usize, target: bool) -> i32 {
    window::format(pixel, target)
}

// SAFETY: The caller supplies the copied scalar fields of an initialized raster.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_window_reads(
    raster: Raster,
    half_source: bool,
    half_target: bool,
    float_output: bool,
    ignore_color: bool,
) -> Reads {
    raster.reads(half_source, half_target, float_output, ignore_color)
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
