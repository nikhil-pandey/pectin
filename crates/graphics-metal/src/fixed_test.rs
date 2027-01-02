//! Checked renderer records shared by the host workload and live Pi scene.
//! The two executables link separate native objects and IOKit connections.
use super::{Layout, Stream, pectin_mesh};
use crate::fixed_geometry::Quad;
use crate::fixed_pass::Target;
use crate::fixed_texture::Texture;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr::{null, null_mut};

#[repr(C)]
#[derive(Default)]
struct Info {
    ident: [u32; 7],
    version: u32,
    revision: u32,
    other: [u32; 17],
    counters: [u64; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Buffer {
    handle: u32,
    address: u32,
    size: u64,
    cpu: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Commands {
    base: *mut u8,
    cursor: *mut u8,
    address: u32,
    capacity: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Pass {
    target: Target,
    binning: Commands,
    rendering: Commands,
    indirect_bytes: u32,
    vertex_bytes: u32,
    dependencies: [u32; 28],
    dependency_count: u32,
    draws: u32,
    active: bool,
}

impl Pass {
    fn reference(&mut self, handle: u32) {
        self.dependency_count =
            crate::fixed_geometry::reference(&mut self.dependencies, self.dependency_count, handle);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Renderer {
    connection: u32,
    initialized: bool,
    draw_index_record: bool,
    programs: Buffer,
    tiles: Buffer,
    tile_state: Buffer,
    binning: Buffer,
    rendering: Buffer,
    indirect: Buffer,
    vertices: Buffer,
    pass: Pass,
    passes: u64,
    draws: u64,
    dispatches: u64,
    microseconds: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Inputs {
    constants: *const u32,
    storage: [u32; 3],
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

macro_rules! layout {
    ($ty:ty, $size:literal, $alignment:literal, $($field:ident = $offset:literal),+) => {
        const _: () = {
            assert!(size_of::<$ty>() == $size && align_of::<$ty>() == $alignment);
            $(assert!(offset_of!($ty, $field) == $offset);)+
        };
    };
}

layout!(Buffer, 24, 8, address = 4, size = 8, cpu = 16);
layout!(Commands, 24, 8, cursor = 8, address = 16, capacity = 20);
layout!(
    Pass,
    224,
    8,
    binning = 40,
    rendering = 64,
    indirect_bytes = 88,
    vertex_bytes = 92,
    dependencies = 96,
    dependency_count = 208,
    draws = 212,
    active = 216
);
layout!(
    Renderer,
    432,
    8,
    initialized = 4,
    draw_index_record = 5,
    programs = 8,
    tiles = 32,
    tile_state = 56,
    binning = 80,
    rendering = 104,
    indirect = 128,
    vertices = 152,
    pass = 176,
    dispatches = 416,
    microseconds = 424
);
layout!(Inputs, 24, 8, storage = 8);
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
layout!(Info, 136, 8, version = 28, revision = 32, counters = 104);

// SAFETY: native/fixed.c publishes immutable addresses of the real inline
// encoders and checks the borrowed records against the same native headers.
unsafe extern "C" {
    safe static pectin_test_initialize: unsafe extern "C" fn(&mut Renderer, u32, &Info) -> bool;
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
mod host;
#[cfg(feature = "fixed-scene")]
#[path = "fixed_test/scene.rs"]
mod scene;
