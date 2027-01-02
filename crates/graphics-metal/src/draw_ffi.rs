//! The Metal plug-in retains the pipeline and its shader names.
#![allow(
    unsafe_code,
    reason = "Metal shader names, configuration bytes and synchronous pixel borrows"
)]

#[cfg(test)]
mod tests;

use crate::draw::{self, Air, Classification, Route, Shader};
use crate::fragment::{self, blend};
use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<Classification>() == 15 && align_of::<Classification>() == 1);
    assert!(offset_of!(Classification, vertex) == 0 && offset_of!(Classification, fragment) == 1);
    assert!(offset_of!(Classification, matrix) == 2 && offset_of!(Classification, operation) == 3);
    assert!(offset_of!(Classification, inputs) == 4 && offset_of!(Classification, glass_tint) == 6);
    assert!(
        offset_of!(Classification, plus_darker) == 7 && offset_of!(Classification, texture) == 8
    );
    assert!(offset_of!(Classification, blend) == 9 && offset_of!(Classification, float_out) == 10);
    assert!(
        offset_of!(Classification, unbounded) == 11
            && offset_of!(Classification, ignore_color) == 12
    );
    assert!(offset_of!(Classification, blur_taps) == 13 && offset_of!(Classification, blur) == 14);
    assert!(size_of::<Shader>() == 16 && align_of::<Shader>() == 4);
    assert!(offset_of!(Shader, vertex) == 0 && offset_of!(Shader, fragment) == 4);
    assert!(offset_of!(Shader, texture) == 8 && offset_of!(Shader, input) == 12);
    assert!(size_of::<Route>() == 4 && align_of::<Route>() == 1);
    assert!(offset_of!(Route, try_air) == 0 && offset_of!(Route, legacy) == 1);
    assert!(offset_of!(Route, skip) == 2 && offset_of!(Route, dynamic) == 3);
    assert!(size_of::<Air>() == 1);
};

/// # Safety
/// Each name must be a readable, immutable, NUL-terminated C string for this call.
// SAFETY: Unique symbol declared by native/draw.h. Only output codes and flags are returned.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_classify(
    vertex: *const c_char,
    fragment: *const c_char,
    descriptor: bool,
    glass: bool,
    bvcm: bool,
    vcm_as_image: bool,
) -> Classification {
    // SAFETY: The encoder retains both NSStrings and substitutes "" for missing names.
    let vertex = unsafe { CStr::from_ptr(vertex) }.to_bytes();
    // SAFETY: The fragment has the same lifetime and termination guarantee as the vertex.
    let fragment = unsafe { CStr::from_ptr(fragment) }.to_bytes();
    draw::classify(vertex, fragment, descriptor, glass, bvcm, vcm_as_image)
}

/// # Safety
/// Each non-null name must be a readable, immutable, NUL-terminated C string for this call.
// SAFETY: Unique native/draw.h symbol for the application pipeline.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_application_fragment(
    vertex: *const c_char,
    fragment: *const c_char,
) -> bool {
    if vertex.is_null() || fragment.is_null() {
        return false;
    }
    // SAFETY: The application pipeline supplies both live UTF8Strings.
    let (vertex, fragment) = unsafe { (CStr::from_ptr(vertex), CStr::from_ptr(fragment)) };
    draw::application_fragment(vertex.to_bytes(), fragment.to_bytes())
}

/// # Safety
/// For a non-null configuration of at least 40 bytes, lend the count at
/// byte 36 and the first byte of each active record, up to two.
unsafe fn requires_air(config: *const u8, length: usize) -> bool {
    if config.is_null() || length < 40 {
        return false;
    }
    // SAFETY: The count byte is initialized by the encoder. Leave inactive
    // records and gaps between fields entirely unread.
    let count = unsafe { *config.add(36) };
    fragment::requires_air(count, |index| {
        // SAFETY: The planner requests only active indices zero and one.
        unsafe { *config.add(16 * index) }
    })
}

/// # Safety
/// The configuration must satisfy requires_air until the call returns.
// SAFETY: Sole native/draw.h entry. No pointer escapes the routing check.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_draw_route(
    shader: Shader,
    primitive: usize,
    forced: bool,
    air: bool,
    mask: u8,
    config: *const u8,
    length: usize,
) -> Route {
    // SAFETY: The encoder retains the inline storage or buffer during the query.
    let dynamic = unsafe { requires_air(config, length) };
    shader.route(primitive, forced, air, mask, dynamic)
}

// SAFETY: Unique native/draw.h symbol. The AIR choice is output only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_draw_air(
    shader: Shader,
    mode: i32,
    prepared: bool,
    required: bool,
    same_pass: bool,
    draws: u32,
) -> Air {
    shader.air(mode, prepared, required, same_pass, draws)
}

// SAFETY: Unique native/fragment.h symbol taking copied Metal blend factors.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_source_over(
    src: u32,
    dst: u32,
    op: u32,
    src_alpha: u32,
    dst_alpha: u32,
    op_alpha: u32,
) -> bool {
    crate::window::source_over([src, dst, op, src_alpha, dst_alpha, op_alpha])
}

// SAFETY: Unique native/fragment.h symbol taking two packed pixels.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_add_channels(src: u32, dst: u32) -> u32 {
    blend::add_channels(src, dst)
}

/// # Safety
/// Lend the initialized matrix and source, and a separate writable output.
// SAFETY: Sole native/fragment.h transform. No borrowed storage escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_transform_rgba(
    columns: &[f32; 20],
    src: &[f32; 4],
    out: &mut MaybeUninit<[f32; 4]>,
) {
    out.write(blend::transform_rgba(columns, src));
}

/// # Safety
/// Lend four aligned binary16 words exclusively and four separate source floats.
// SAFETY: Sole native/fragment.h extended blend. Both pixels stay live until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_add_extended(dst: &mut [u16; 4], src: &[f32; 4], mask: u32) {
    blend::add_extended(dst, src, mask);
}
