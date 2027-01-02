//! Offline fixed renderer, packet writers and simulated IOKit clients.
use super::geometry::Span;
use super::*;
use crate::bitmap::{Bitmap, Clip, Coverage};
use crate::fixed_draw_ffi::{Bindings, Layout, Range};
use crate::fixed_geometry::{Mesh, Stage};
use crate::fixed_pass::Batch;
use crate::layer::Layer;
use core::ffi::CStr;

use super::desktop::DesktopPass;
use crate::desktop::Quad as DesktopInput;

#[path = "draw.rs"]
mod draw;
#[path = "encoders.rs"]
mod encoders;

#[path = "display.rs"]
pub(in crate::fixed_draw_ffi::renderer) mod display;
#[path = "resources.rs"]
pub(in crate::fixed_draw_ffi::renderer) mod resources;

// SAFETY: libSystem prints the supplied NUL-terminated string synchronously.
unsafe extern "C" {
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
