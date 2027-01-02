//! Clear and display operations for the native draw and scanout comparisons.
#![allow(unsafe_code, reason = "Unique validation.h exports")]

use crate::validation::Surface;
use crate::validation::presentation::{self, Clear, Color, Quad};

// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_plan_clear(dst: Surface, input: Color) -> Clear {
    dst.clear(input)
}

// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_display_pair(src: Surface, display: Surface) -> bool {
    src.can_pair(&display)
}

// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_tile_copy(src: Surface, display: Surface, count: i32) -> bool {
    src.can_copy_tiles(&display, count)
}

// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_full_quad(width: u32, height: u32, color: Color, copy: bool) -> Quad {
    presentation::quad(width, height, color, copy)
}
