//! Ring decisions used by the native display, storage and draw-plan comparisons.
#![allow(
    unsafe_code,
    reason = "Unique C export names for the native comparisons"
)]

use crate::rings::{self, Placement, Reservation, Streams, Usage};

// SAFETY: Unique rings.h export with checked record layouts.
#[unsafe(no_mangle)]
extern "C" fn pectin_draw_streams(used: Usage, vertices: u32, params: u32) -> Streams {
    used.streams(vertices, params)
}

// SAFETY: Unique rings.h export with checked record layouts.
#[unsafe(no_mangle)]
extern "C" fn pectin_upload_placement(used: Usage, bytes: u32, pack_small: bool) -> Placement {
    used.placement(bytes, pack_small)
}

// SAFETY: Unique rings.h export with checked Reservation layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_reserve(add: Reservation, bytes: u32, hit: bool) -> Reservation {
    add.add(bytes, hit)
}

// SAFETY: Unique rings.h export with checked Reservation layout.
#[unsafe(no_mangle)]
extern "C" fn pectin_ring_fits(add: Reservation) -> bool {
    add.fits()
}

// SAFETY: Unique rings.h export with checked record layouts.
#[unsafe(no_mangle)]
extern "C" fn pectin_rings_full(
    used: Usage,
    add: Reservation,
    vertices: u32,
    params: u32,
    foreign: u32,
) -> bool {
    used.full(add, vertices, params, foreign)
}

// SAFETY: Unique by-value rings.h export.
#[unsafe(no_mangle)]
extern "C" fn pectin_cache_capacity(bytes: u64) -> u32 {
    rings::cache_capacity(bytes)
}
