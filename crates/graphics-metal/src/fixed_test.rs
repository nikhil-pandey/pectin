//! Host and hardware-only fixed rendering workloads.
use super::{
    Buffer, Draw, Info, Inputs, Renderer, Stream, client, commands, geometry, pass, texture,
};
#[cfg(feature = "fixed-test")]
use super::{Commands, Pass, desktop};
use crate::fixed_draw_ffi::pectin_mesh;
use crate::fixed_geometry::Quad;
use crate::fixed_pass::Target;
use crate::fixed_texture::Texture;
use core::ffi::{c_char, c_void};
#[cfg(feature = "fixed-test")]
use core::mem::offset_of;
use core::ptr::{null, null_mut};

#[cfg(feature = "fixed-test")]
#[path = "fixed_test/host.rs"]
pub(super) mod host;
#[cfg(feature = "fixed-scene")]
#[path = "fixed_test/scene.rs"]
mod scene;
