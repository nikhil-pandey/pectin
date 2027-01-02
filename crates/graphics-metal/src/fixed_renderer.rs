//! Checked renderer records shared by the Metal device, simulated user
//! client and live Pi scene.
use super::{Layout, Range, Stream};
use crate::fixed_pass::Target;
use core::mem::offset_of;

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

macro_rules! layout {
    ($ty:ty, $size:literal, $alignment:literal, $($field:ident = $offset:literal),+) => {
        const _: () = {
            assert!(size_of::<$ty>() == $size && align_of::<$ty>() == $alignment);
            $(assert!(offset_of!($ty, $field) == $offset);)+
        };
    };
}

layout!(Buffer, 24, 8, handle = 0, address = 4, size = 8, cpu = 16);
layout!(
    Commands,
    24,
    8,
    base = 0,
    cursor = 8,
    address = 16,
    capacity = 20
);
layout!(
    Pass,
    224,
    8,
    target = 0,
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
    connection = 0,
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
    passes = 400,
    draws = 408,
    dispatches = 416,
    microseconds = 424
);
layout!(Inputs, 24, 8, storage = 8);
layout!(Info, 136, 8, version = 28, revision = 32, counters = 104);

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
    pipe = 0,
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

#[repr(C)]
struct Program {
    offset: u16,
    uniforms: Range,
    threads: u8,
    single_segment: u8,
    vpm_in: u8,
    vpm_out: u8,
    input_segments: u8,
    output_segments: u8,
    inputs: u8,
    writes_z: u8,
    disable_early_z: u8,
    center_w: u8,
    lock_scoreboard: u8,
    implicit_point_line: u8,
    attributes: [u8; 4],
}

layout!(
    Program,
    22,
    2,
    offset = 0,
    uniforms = 2,
    threads = 6,
    single_segment = 7,
    vpm_in = 8,
    vpm_out = 9,
    input_segments = 10,
    output_segments = 11,
    inputs = 12,
    writes_z = 13,
    disable_early_z = 14,
    center_w = 15,
    lock_scoreboard = 16,
    implicit_point_line = 17,
    attributes = 18
);

// Match the records emitted by Mesa 26.3.2 src/broadcom/cle/gen_pack_header.py.
// graphics/metal/renderer/packets.h checks the packer signature and layout.
macro_rules! record {
    ($record:ident, $mesa:ident, $bytes:literal, $($field:ident : $ty:ty => $offset:literal),+ $(,)?) => {
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct $record {
            $($field: $ty,)+
        }

        const _: () = {
            assert!(size_of::<$record>() == $bytes && align_of::<$record>() == 4);
            $(assert!(offset_of!($record, $field) == $offset);)+
        };

        impl $record {
            /// # Safety
            /// The caller must reserve the entire encoded record at output.
            unsafe fn pack(self, output: *mut u8) {
                // SAFETY: The packer has the checked Mesa signature. The
                // freestanding relocation macro ignores the first argument.
                unsafe extern "C" {
                    #[link_name = concat!("pectin_pack_", stringify!($mesa))]
                    safe static PACK: unsafe extern "C" fn(*mut core::ffi::c_void, *mut u8, &$record);
                }
                // SAFETY: The caller owns the output. Mesa retains neither pointer.
                unsafe { PACK(core::ptr::null_mut(), output, &self) };
            }
        }
    };
}

impl Renderer {
    fn indirect_stream(&self) -> Stream {
        Stream {
            size: self.indirect.size,
            base: self.indirect.address,
            used: self.pass.indirect_bytes,
        }
    }
}

#[path = "fixed_client.rs"]
mod client;
#[path = "fixed_commands.rs"]
mod commands;
#[path = "fixed_desktop.rs"]
mod desktop;
#[path = "display_ffi.rs"]
mod display;
#[path = "fixed_geometry_ffi.rs"]
mod geometry;
#[path = "fixed_packets.rs"]
mod packets;
#[path = "fixed_pass_ffi.rs"]
mod pass;
#[path = "fixed_texture_ffi.rs"]
mod texture;

#[cfg(any(feature = "fixed-test", feature = "fixed-scene"))]
#[path = "fixed_test.rs"]
mod fixed_test;
