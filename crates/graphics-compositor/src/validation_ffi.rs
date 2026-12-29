//! Static diagnostics for validation.h. Native decline logging owns no strings.
#![allow(unsafe_code, reason = "unique validation.h exports")]
use crate::validation::Surface;
use core::ffi::CStr;
#[cfg(feature = "comparison")]
use core::ffi::c_char;

#[repr(C)]
pub(crate) struct Destination {
    surface: Surface,
    op: i32,
    blend: i32,
    edge: i32,
    taps: i32,
    formats: [i32; 2],
}

impl Destination {
    pub(crate) fn validate(self) -> Result<(), &'static CStr> {
        self.surface
            .target(self.op, self.blend, self.edge, self.taps, self.formats)
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Destination>() == 112 && align_of::<Destination>() == 4);
    assert!(offset_of!(Destination, surface) == 0 && offset_of!(Destination, op) == 88);
    assert!(offset_of!(Destination, blend) == 92 && offset_of!(Destination, edge) == 96);
    assert!(offset_of!(Destination, taps) == 100 && offset_of!(Destination, formats) == 104);
};

#[cfg(feature = "comparison")]
fn reason(result: Result<(), &'static CStr>) -> *const c_char {
    result.err().map_or(core::ptr::null(), CStr::as_ptr)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique validation.h export. The by-value descriptor contains only integers.
#[unsafe(no_mangle)]
extern "C" fn pectin_validate_target(dst: Destination) -> *const c_char {
    reason(dst.validate())
}

#[cfg(feature = "comparison")]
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

#[cfg(feature = "comparison")]
use crate::validation::presentation::{self, Clear, Color, Quad};

#[cfg(feature = "comparison")]
// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_plan_clear(dst: Surface, input: Color) -> Clear {
    dst.clear(input)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_display_pair(src: Surface, display: Surface) -> bool {
    src.can_pair(&display)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_tile_copy(src: Surface, display: Surface, count: i32) -> bool {
    src.can_copy_tiles(&display, count)
}

#[cfg(feature = "comparison")]
// SAFETY: Unique validation.h export with checked by-value records.
#[unsafe(no_mangle)]
extern "C" fn pectin_full_quad(width: u32, height: u32, color: Color, copy: bool) -> Quad {
    presentation::quad(width, height, color, copy)
}
