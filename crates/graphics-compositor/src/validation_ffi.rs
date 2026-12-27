//! Static diagnostics for validation.h. Native decline logging owns no strings.
#![allow(unsafe_code, reason = "unique validation.h exports")]
use crate::validation::Surface;
use core::ffi::{CStr, c_char};

fn reason(result: Result<(), &'static CStr>) -> *const c_char {
    result.err().map_or(core::ptr::null(), CStr::as_ptr)
}

// SAFETY: Unique validation.h export. The by-value descriptor contains only integers.
#[unsafe(no_mangle)]
extern "C" fn pectin_validate_target(
    dst: Surface,
    op: i32,
    blend: i32,
    edge: i32,
    taps: i32,
    first: i32,
    second: i32,
) -> *const c_char {
    reason(dst.target(op, blend, edge, taps, [first, second]))
}

// SAFETY: Unique validation.h export with the same by-value descriptor.
#[unsafe(no_mangle)]
extern "C" fn pectin_validate_texture(
    src: Surface,
    op: i32,
    index: i32,
    target: u32,
) -> *const c_char {
    reason(src.texture(op, index, target))
}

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
