//! Host and hardware-only fixed rendering workloads.
#[cfg(feature = "fixed-test")]
use super::Commands;
use super::{Buffer, Info, Inputs, Pass, Renderer, Stream, client};
use crate::fixed_draw_ffi::{Layout, pectin_mesh};
use crate::fixed_geometry::Quad;
use crate::fixed_pass::Target;
use crate::fixed_texture::Texture;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr::{null, null_mut};

impl Pass {
    fn reference(&mut self, handle: u32) {
        self.dependency_count =
            crate::fixed_geometry::reference(&mut self.dependencies, self.dependency_count, handle);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Draw {
    pipe: i32,
    layout: *const Layout,
    vertex: u32,
    limit: u32,
    first: u32,
    count: u32,
    index: u32,
    index_bytes: u32,
    index_width: u32,
    bindings: Inputs,
    cull: bool,
    depth: bool,
    write_depth: bool,
    blend: i32,
}

layout!(
    Draw,
    80,
    8,
    layout = 8,
    vertex = 16,
    limit = 20,
    first = 24,
    count = 28,
    index = 32,
    index_bytes = 36,
    index_width = 40,
    bindings = 48,
    cull = 72,
    depth = 73,
    write_depth = 74,
    blend = 76
);
// SAFETY: native/fixed.c publishes immutable addresses of the real inline
// encoders and checks the borrowed records against the same native headers.
unsafe extern "C" {
    safe static pectin_test_draw: unsafe extern "C" fn(&mut Renderer, Draw) -> i32;
    safe static pectin_test_sampler: unsafe extern "C" fn(
        &mut Renderer,
        Texture,
        u32,
        bool,
        bool,
        bool,
        &mut u32,
        &mut u32,
    ) -> bool;
    safe static pectin_test_begin_pass: unsafe extern "C" fn(&mut Renderer, Target) -> bool;
    safe static pectin_test_clip: unsafe extern "C" fn(&mut Renderer, u32, u32, u32, u32);
    safe static pectin_test_draw_quad:
        unsafe extern "C" fn(&mut Renderer, i32, Quad, Inputs, u32, i32) -> bool;
}

#[cfg(feature = "fixed-test")]
#[path = "fixed_test/host.rs"]
pub(super) mod host;
#[cfg(feature = "fixed-scene")]
#[path = "fixed_test/scene.rs"]
mod scene;
