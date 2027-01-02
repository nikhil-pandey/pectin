//! Host and hardware-only fixed rendering workloads.
#[cfg(feature = "fixed-test")]
use super::Commands;
use super::{Buffer, Draw, Info, Inputs, Pass, Renderer, Stream, client, commands, pass, texture};
use crate::fixed_draw_ffi::pectin_mesh;
use crate::fixed_geometry::Quad;
use crate::fixed_pass::Target;
use crate::fixed_texture::Texture;
use core::ffi::{c_char, c_void};
#[cfg(feature = "fixed-test")]
use core::mem::offset_of;
use core::ptr::{null, null_mut};

impl Pass {
    fn reference(&mut self, handle: u32) {
        self.dependency_count =
            crate::fixed_geometry::reference(&mut self.dependencies, self.dependency_count, handle);
    }
}

// SAFETY: native/fixed.c publishes immutable addresses of the real inline
// encoders and checks the borrowed records against the same native headers.
unsafe extern "C" {
    safe static pectin_test_draw_quad:
        unsafe extern "C" fn(&mut Renderer, i32, Quad, Inputs, u32, i32) -> bool;
}

#[cfg(feature = "fixed-test")]
#[path = "fixed_test/host.rs"]
pub(super) mod host;
#[cfg(feature = "fixed-scene")]
#[path = "fixed_test/scene.rs"]
mod scene;
