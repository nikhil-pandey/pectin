//! Device limits and caller-specific family queries from graphics/metal/device.m at 3b4a9627.
#![forbid(unsafe_code)]

use crate::descriptor::Limits;
use core::ffi::CStr;

// The selector aliases used by Metal and WindowServer read the same frozen
// feature profile. The compiler supplies the binding and threadgroup limits.
#[repr(C)]
pub(crate) struct Profile {
    pub feature_profile: u32,
    pub read_write_textures: u32,
    pub argument_buffers: u32,
    pub argument_samplers: u32,
    pub linear_alignment: u32,
    pub surface_alignment: u32,
    pub constant_alignment: u32,
    pub texture_buffer_width: u32,
    pub viewports: u32,
    pub threads_per_axis: u32,
    pub depth24_stencil8: bool,
    pub raster_order_groups: bool,
    pub programmable_samples: bool,
    pub barycentric_coordinates: bool,
    pub bc_compression: bool,
    pub counter_sampling: bool,
    pub float_filtering: bool,
    pub float_msaa: bool,
    pub query_texture_lod: bool,
    pub nonuniform_groups: bool,
    pub render_function_pointers: bool,
    pub pull_interpolation: bool,
    pub function_pointers: bool,
    pub dynamic_libraries: bool,
    pub raytracing: bool,
    pub primitive_motion_blur: bool,
    pub unified_memory: bool,
    pub low_power: bool,
    pub headless: bool,
    pub removable: bool,
    pub legacy_feature_sets: bool,
    pub priority_band: bool,
    pub dynamic_stride: bool,
    pub indirect_command_buffers: bool,
    pub surface_buffers: bool,
    pub srgb_writes: bool,
    pub bgr10a2: bool,
    pub display_p3: bool,
    pub framebuffer_read: bool,
    pub texture_swizzle: bool,
    pub compute_stage_input: bool,
}

pub(crate) const PROFILE: Profile = Profile {
    feature_profile: 10001,
    read_write_textures: 1,
    argument_buffers: 0,
    argument_samplers: 96,
    linear_alignment: 64,
    // Core Image checks surfaces with 32-byte rows. QuartzCore's pool needs
    // nonzero constant alignment even for an empty argument.
    surface_alignment: 16,
    constant_alignment: 16,
    texture_buffer_width: 65536,
    viewports: 1,
    threads_per_axis: 1024,
    depth24_stencil8: false,
    raster_order_groups: false,
    programmable_samples: false,
    barycentric_coordinates: false,
    bc_compression: true,
    counter_sampling: false,
    float_filtering: false,
    float_msaa: true,
    query_texture_lod: true,
    nonuniform_groups: true,
    render_function_pointers: false,
    pull_interpolation: false,
    function_pointers: false,
    dynamic_libraries: false,
    raytracing: false,
    primitive_motion_blur: false,
    unified_memory: true,
    low_power: false,
    headless: false,
    removable: false,
    legacy_feature_sets: false,
    priority_band: false,
    dynamic_stride: false,
    indirect_command_buffers: false,
    surface_buffers: true,
    srgb_writes: true,
    bgr10a2: true,
    display_p3: true,
    framebuffer_read: true,
    texture_swizzle: true,
    compute_stage_input: false,
};

// Keep the dimensions advertised to Core Animation and Core Image identical to
// the allocation checks. Mesa allows larger single-sample 2D textures on V3D.
pub(crate) const TEXTURE_LIMITS: Limits = Limits {
    dimension: 4096,
    dimension_2d: 7680,
    dimension_3d: 2048,
    layers: 2048,
};

#[repr(C)]
pub(crate) struct Memory {
    pub max_buffer: usize,
    pub shared: u64,
}

pub(crate) fn memory(bytes: u64) -> Memory {
    const GIB: u64 = 1 << 30;
    // A failed sysctl and a zero reading both use the 4 GiB profile. Preserve
    // the native division order and the 32-bit GPU address space ceiling.
    let ram = if bytes == 0 { 4 * GIB } else { bytes };
    Memory {
        max_buffer: if ram > 6 * GIB { 1 << 30 } else { 1 << 29 },
        shared: (ram / 4 * 3).min(4 * GIB),
    }
}

#[derive(Default)]
pub(crate) struct Family {
    pub supported: bool,
    pub program: Option<&'static CStr>,
    pub library: Option<&'static CStr>,
    pub symbol: Option<&'static CStr>,
    pub alternative: Option<&'static CStr>,
}

pub(crate) fn family(id: isize) -> Family {
    // Applications get Common1. WebKit checks Mac2 at WebGL startup. The
    // renderer and pixel format tables have their own narrower exceptions.
    let mut rule = Family::default();
    match id {
        3001 => rule.supported = true,
        2002 => rule.program = Some(c"com.apple.WebKit.GPU"),
        1007 => rule.library = Some(c"AppleMetalOpenGLRenderer"),
        1001 | 1002 => {
            rule.library = Some(c"Metal");
            rule.symbol = Some(c"MTLPixelFormatGetInfo");
            rule.alternative = Some(c"libANGLE-shared.dylib");
        }
        _ => {}
    }
    rule
}

pub(crate) const MULTISAMPLE_COUNT: usize = 4;
pub(crate) const MAX_VIEWS: usize = 1;

#[repr(u8)]
pub(crate) enum Views {
    Empty,
    Single,
    Multiple,
    Offsets,
}

pub(crate) fn views(count: usize, offsets: bool) -> Views {
    // The encoder ignores zero, but the device advertises only one view.
    match count {
        0 => Views::Empty,
        MAX_VIEWS if offsets => Views::Offsets,
        MAX_VIEWS => Views::Single,
        _ => Views::Multiple,
    }
}

#[repr(C)]
pub(crate) struct Samples {
    pub positions: [[f32; 2]; MULTISAMPLE_COUNT],
    pub supported: bool,
}

pub(crate) fn samples(count: usize) -> Samples {
    // V3D's four fixed positions in tile buffer order. The driver also
    // returns the pixel center for every sample of an unsupported count.
    Samples {
        positions: if count == MULTISAMPLE_COUNT {
            [
                [0.375, 0.125],
                [0.875, 0.375],
                [0.125, 0.625],
                [0.625, 0.875],
            ]
        } else {
            [[0.5; 2]; MULTISAMPLE_COUNT]
        },
        supported: matches!(count, 1 | MULTISAMPLE_COUNT),
    }
}
