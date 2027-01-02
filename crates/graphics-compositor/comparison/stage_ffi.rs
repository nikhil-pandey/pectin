//! Raster callback for the native draw comparison.
#![allow(unsafe_code, reason = "Unique stage.h raster export")]

use crate::stage;

// SAFETY: Unique stage.h export. All arguments and the result are value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_raster_plan(draw: stage::Draw, triangle_limit: u32) -> stage::Raster {
    draw.raster(triangle_limit)
}
