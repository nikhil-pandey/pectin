//! Fixed renderer records used by the macOS host workloads. The checked
//! function pointers in native/fixed.c name the inline production encoders.
use super::{Bindings, Layout, Range, Stream, pectin_mesh, pectin_quad};
use crate::bitmap::{Bitmap, Clip, Coverage};
use crate::fixed_geometry::{Quad, Stage};
use crate::fixed_pass::{Batch, Target};
use crate::fixed_texture::Texture;
use crate::layer::Layer;
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use core::ptr::{null, null_mut};

#[path = "fixed_test/draw.rs"]
mod draw;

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

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Span {
    data: *const u8,
    bytes: usize,
    offset: usize,
}

#[repr(C)]
struct MeshInput {
    constants: [u32; 44],
    has_uv: bool,
}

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
layout!(Span, 24, 8, bytes = 8, offset = 16);
layout!(MeshInput, 180, 4, has_uv = 176);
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

// SAFETY: These immutable addresses are initialized by native/fixed.c with
// the actual inline functions. The layouts above and the native headers
// check both sides of each call. The caller retains all pointed-to storage.
unsafe extern "C" {
    safe static pectin_test_draw: unsafe extern "C" fn(&mut Renderer, Draw) -> i32;
    safe static pectin_test_shader_state:
        unsafe extern "C" fn(&mut Renderer, &Draw, &mut u32) -> bool;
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
    safe static pectin_test_batch: unsafe extern "C" fn(&mut Renderer) -> Batch;
    safe static pectin_test_mesh_input: unsafe extern "C" fn(*const u8, usize) -> MeshInput;
    safe static pectin_test_draw_quad:
        unsafe extern "C" fn(&mut Renderer, i32, Quad, Inputs, u32, i32) -> bool;
    safe static pectin_test_stage_mesh:
        unsafe extern "C" fn(&mut Renderer, Span, bool, usize, usize, Span, u32, &mut u32) -> Stage;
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
    fn pectin_test_saxpy(ctx: &Renderer, inputs: &Inputs, output: *mut Bindings, range: *mut Range);
    fn puts(message: *const c_char) -> i32;
}

fn report(message: &CStr) {
    // SAFETY: The NUL-terminated string remains readable throughout puts.
    unsafe { puts(message.as_ptr()) };
}

// SAFETY: Only the simulated IOKit client for this fixture supplies the symbol.
#[unsafe(no_mangle)]
extern "C" fn pectin_test_method(
    _: u32,
    _: u32,
    _: *const u64,
    _: u32,
    _: *const c_void,
    _: usize,
    _: *mut u64,
    _: *mut u32,
    _: *mut c_void,
    _: *mut usize,
) -> i32 {
    panic!("a clipped desktop layer cannot submit a batch")
}

// SAFETY: This archive supplies the only entry point in the host executable.
#[unsafe(export_name = "main")]
extern "C" fn fixed_renderer() -> i32 {
    draw::run();
    0
}
