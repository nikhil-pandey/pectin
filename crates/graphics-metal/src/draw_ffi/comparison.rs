//! Operations called individually by the existing native fragment fixtures.

use crate::{fragment, window};
use core::ffi::{CStr, c_char};

/// # Safety
/// Lend the same count and active image bytes as the native draw route.
// SAFETY: Sole comparison definition for fragment_inputs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn fragment_requires_air(config: *const u8, length: usize) -> i32 {
    // SAFETY: The fixture keeps the configuration live through this call.
    i32::from(unsafe { super::requires_air(config, length) })
}

// SAFETY: Sole image_inputs.h comparison entry for a copied function number.
#[unsafe(no_mangle)]
extern "C" fn rv_input_for_function(function: u32) -> i32 {
    fragment::image_function(function)
        .unwrap_or_default()
        .into()
}

/// # Safety
/// Supply an immutable, NUL-terminated name for this call.
// SAFETY: Sole image_inputs.h comparison entry for the three-byte name.
#[unsafe(no_mangle)]
unsafe extern "C" fn rv_input_for_name(name: *const c_char) -> i32 {
    // SAFETY: Fixture names are live terminated strings, including short names.
    let bytes = unsafe { CStr::from_ptr(name) }.to_bytes();
    fragment::image_name(bytes).unwrap_or_default().into()
}

// SAFETY: Sole fragment_blend.h comparison entry for a copied blend code.
#[unsafe(no_mangle)]
extern "C" fn fragment_blend_code(code: u32) -> i32 {
    fragment::blend_function(code) as i32
}

/// # Safety
/// Lend four initialized token bytes for this call.
// SAFETY: Sole fragment_blend.h comparison entry for a four-byte token.
#[unsafe(no_mangle)]
unsafe extern "C" fn fragment_blend_token(token: *const u8) -> i32 {
    // SAFETY: The fixture supplies a four-byte prefix, possibly followed by modifiers.
    let bytes = unsafe { &*token.cast::<[u8; 4]>() };
    bytes
        .strip_prefix(b"B")
        .map_or(0, |suffix| fragment::blend_name(suffix) as i32)
}

// SAFETY: Sole fragment_blend.h comparison entry for copied blend factors.
#[unsafe(no_mangle)]
extern "C" fn fragment_source_over(
    src: u32,
    dst: u32,
    op: u32,
    src_a: u32,
    dst_a: u32,
    op_a: u32,
) -> i32 {
    i32::from(window::source_over([src, dst, op, src_a, dst_a, op_a]))
}

// SAFETY: Sole fragment_blend.h comparison entry for copied SDF state.
#[unsafe(no_mangle)]
extern "C" fn fragment_sdf_output(
    blend: i32,
    blending: i32,
    over: i32,
    unbounded: i32,
    opaque: i32,
) -> i32 {
    i32::from(window::sdf_output(
        blend,
        blending != 0,
        over != 0,
        unbounded != 0,
        opaque != 0,
    ))
}
