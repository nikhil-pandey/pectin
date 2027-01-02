//! Offline fixed renderer, packet writers and simulated IOKit clients.
use super::geometry::Span;
use super::*;
use crate::bitmap::{Bitmap, Clip, Coverage};
use crate::fixed_draw_ffi::{Bindings, Layout, Range};
use crate::fixed_geometry::{Mesh, Stage};
use crate::fixed_pass::Batch;
use crate::layer::Layer;
use core::ffi::CStr;

#[repr(C)]
#[derive(Default)]
struct DesktopPass {
    engine: *mut Renderer,
    active: bool,
    elapsed: u64,
}

#[repr(C)]
#[derive(Default)]
struct DesktopInput {
    pipeline: i32,
    alpha_offset: u32,
    width: u32,
    height: u32,
    pitch: u32,
    flags: u32,
    alpha_pitch: u32,
}

layout!(DesktopPass, 24, 8, active = 8, elapsed = 16);
layout!(
    DesktopInput,
    28,
    4,
    alpha_offset = 4,
    width = 8,
    height = 12,
    pitch = 16,
    flags = 20,
    alpha_pitch = 24
);

#[path = "draw.rs"]
mod draw;
#[path = "encoders.rs"]
mod encoders;

#[path = "display.rs"]
mod display;
#[path = "resources.rs"]
pub(in crate::fixed_draw_ffi::renderer) mod resources;

// SAFETY: These immutable addresses are initialized by native/fixed.c with
// the actual inline functions. The layouts above and the native headers
// check both sides of each call. The caller retains all pointed-to storage.
unsafe extern "C" {
    safe static pectin_test_desktop_input:
        unsafe extern "C" fn(&mut DesktopInput, Bitmap, Coverage, Bitmap, Layer) -> bool;
    safe static pectin_test_desktop_draw: unsafe extern "C" fn(
        &mut DesktopPass,
        Bitmap,
        u32,
        u32,
        *const DesktopInput,
        u32,
        u32,
        Layer,
        Clip,
    ) -> bool;
    fn puts(message: *const c_char) -> i32;
}

fn report(message: &CStr) {
    // SAFETY: The NUL-terminated string remains readable throughout puts.
    unsafe { puts(message.as_ptr()) };
}

// SAFETY: This archive supplies the only entry point in the host executable.
#[unsafe(export_name = "main")]
extern "C" fn fixed_renderer() -> i32 {
    encoders::run();
    draw::run();
    resources::run();
    display::run();
    0
}
