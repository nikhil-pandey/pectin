//! V3D 7.1 shader keys and pipeline state. Keep the byte layout of the
//! compiler keys deterministic. The program cache hashes even their padding.

#[cfg(not(test))]
pub(crate) mod builder;
#[cfg(not(test))]
mod cache;
#[cfg(not(test))]
pub(crate) mod ffi;
#[cfg(not(test))]
mod files;
#[cfg(not(test))]
mod mesa;
#[cfg(not(test))]
mod nir;
#[cfg(all(
    not(test),
    any(feature = "diagnostic", native_command_list, native_prepared_test)
))]
pub(crate) use nir::set_variable_interpolation;
#[cfg(not(test))]
pub use nir::{
    NirAlu, NirMetadata, NirOptimization, NirPass, ShaderPrefix, half_to_float, make_temporary,
    set_variable_location, set_variable_smooth, shader_outputs, traversal, variable_location,
    variable_mode, variable_type, variable_width,
};
#[cfg(not(test))]
pub(crate) mod serialization;
#[cfg(not(test))]
mod sys;

#[cfg(all(
    not(test),
    any(
        all(feature = "compiler-test", feature = "hosted"),
        feature = "diagnostic",
        native_byte_dot,
        native_command_list,
        native_prepared_test
    )
))]
pub(crate) use sys::free_cache;

use crate::abi::Buffer;
use crate::job::format::*;
use core::ffi::{CStr, c_void};
use core::mem::{align_of, offset_of, size_of};

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub(crate) struct Shader {
    pub stage: i32,
    pub is_coord: bool,
    pub bo: *mut Buffer,
    pub code_offset: u32,
    pub qpu_count: u32,
    pub prog_data: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct RenderPipeline {
    pub cs: Shader,
    pub vs: Shader,
    pub fs: Shader,
    pub num_vattrs: u32,
    pub vattr_components: [u8; 16],
    pub blend_enable: bool,
    pub rt_uint: bool,
    pub vs_borrowed: bool,
    pub spill_bo: *mut Buffer,
    pub spill_size_per_thread: u32,
    pub msaa: bool,
    pub sample_rate: bool,
    pub vpm_bin_as: u32,
    pub vpm_bin_vc: u32,
    pub vpm_bin_ve: u32,
    pub vpm_as: u32,
    pub vpm_vc: u32,
    pub vpm_ve: u32,
    pub has_gs: bool,
    pub gs_prim: u8,
    pub gs_bin: Shader,
    pub gs: Shader,
    pub vpm_bin_gs_width: u32,
    pub vpm_bin_gd: u32,
    pub vpm_bin_gv: u32,
    pub vpm_gs_width: u32,
    pub vpm_gd: u32,
    pub vpm_gv: u32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct ComputePipeline {
    pub cs: Shader,
    pub local_size: [u32; 3],
    pub shared_size: u32,
    pub spill_bo: *mut Buffer,
    pub spill_size_per_thread: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Inputs {
    pub valid: bool,
    n: u32,
    slots: [u8; 64],
}

impl Inputs {
    #[cfg(feature = "compiler-test")]
    pub fn expected(slots: &[u8]) -> Self {
        let mut inputs = Self {
            valid: true,
            n: slots.len() as u32,
            slots: [0; 64],
        };
        inputs.slots[..slots.len()].copy_from_slice(slots);
        inputs
    }

    fn as_slice(&self) -> Option<&[u8]> {
        self.slots.get(..self.n as usize)
    }
}

#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Blend {
    src_rgb: u8,
    dst_rgb: u8,
    op_rgb: u8,
    src_a: u8,
    dst_a: u8,
    op_a: u8,
}

#[repr(C)]
#[derive(Default)]
struct Samples {
    msaa: bool,
    alpha_to_coverage: bool,
    alpha_to_one: bool,
    points: bool,
    clip_distances: u8,
    logic_op: u8,
    software_blend: bool,
    blend: [Blend; 8],
}

// Program IDs also participate in the cache key.
#[derive(Copy, Clone)]
#[repr(i32)]
enum Stage {
    Fragment = 1,
    Coordinate,
    Vertex,
    Compute,
    Geometry,
    GeometryBin,
}

impl Stage {
    fn name(self) -> &'static CStr {
        match self {
            Self::Fragment => c"fs",
            Self::Coordinate => c"cs",
            Self::Vertex => c"vs",
            Self::Compute => c"comp",
            Self::Geometry => c"gs",
            Self::GeometryBin => c"gs_bin",
        }
    }

    fn mesa_stage(self) -> i32 {
        match self {
            Self::Fragment => 4,
            Self::Coordinate | Self::Vertex => 0,
            Self::Compute => 5,
            Self::Geometry | Self::GeometryBin => 3,
        }
    }
}

// broadcom/compiler/v3d_compiler.h. Use explicit byte fields for all padding,
// including the tail of the base key. Checked by mfv3d_shader_abi.c.
#[repr(C)]
#[derive(Default)]
struct BaseKey {
    samplers: u32,
    last_geometry: bool,
    robust_and_null: [u8; 5],
    pad: [u8; 2],
}

#[repr(C)]
struct VertexKey {
    base: BaseKey,
    outputs: [u8; 64],
    count: u8,
    pad: [u8; 3],
    swap: u32,
    coord: bool,
    point_size: bool,
    clamp: bool,
    tail: u8,
}

#[repr(C)]
struct GeometryKey {
    base: BaseKey,
    outputs: [u8; 64],
    count: u8,
    coord: bool,
    point_size: bool,
    pad: u8,
}

#[repr(C)]
#[derive(Default, Copy, Clone)]
struct ColorFormat {
    format: u32,
    swizzle: [u8; 4],
}

impl ColorFormat {
    fn new(format: u32) -> Self {
        Self {
            format,
            swizzle: [0, 1, 2, 3],
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct FragmentKey {
    base: BaseKey,
    points: bool,
    lines: bool,
    smooth_lines: bool,
    upper_left: bool,
    msaa: bool,
    coverage: bool,
    alpha_to_one: bool,
    early_z: bool,
    software_blend: bool,
    ignore_mask: bool,
    colors: u8,
    swap: u8,
    f32_color: u8,
    norm16: u8,
    snorm: u8,
    clip: u8,
    formats: [ColorFormat; 8],
    blend: [[u32; 6]; 8],
    logic_op: u32,
    point_sprite_mask: u32,
    has_gs: bool,
    pad: [u8; 3],
}

#[allow(
    clippy::large_enum_variant,
    reason = "the fixed-size compiler keys live on the stack without a heap allocator"
)]
enum Key {
    Fragment(FragmentKey),
    Vertex(VertexKey),
    Geometry(GeometryKey),
    Compute(BaseKey),
}

impl Key {
    fn vertex(mask: u32, coord: bool, last: bool, point_size: bool, slots: &[u8]) -> Self {
        let mut outputs = [0; 64];
        outputs[..slots.len()].copy_from_slice(slots);
        Self::Vertex(VertexKey {
            base: BaseKey {
                samplers: mask,
                last_geometry: last,
                ..BaseKey::default()
            },
            outputs,
            count: slots.len() as u8,
            coord,
            point_size,
            pad: [0; 3],
            swap: 0,
            clamp: false,
            tail: 0,
        })
    }

    fn geometry(coord: bool, point_size: bool, slots: &[u8]) -> Self {
        let mut outputs = [0; 64];
        outputs[..slots.len()].copy_from_slice(slots);
        Self::Geometry(GeometryKey {
            base: BaseKey {
                last_geometry: true,
                ..BaseKey::default()
            },
            outputs,
            count: slots.len() as u8,
            coord,
            point_size,
            pad: 0,
        })
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Target {
    #[default]
    Rgba,
    Unsigned,
    Xr10,
}

#[derive(Default)]
struct Targets<'a> {
    mode: Target,
    depth_only: bool,
    swap: bool,
    blend: bool,
    mask: u32,
    formats: &'a [u32],
}

// Mesa 26.3.2 pipe_format values. The tile buffer uses RGBA for BGRA
// attachments. R/B exchange happens in the load/store packets.
fn pipe_format(format: u32) -> (u32, bool) {
    match format {
        RGBA16F => (56, false),                        // R16G16B16A16_FLOAT
        RG16F => (54, false),                          // R16G16_FLOAT
        R16F => (53, false),                           // R16_FLOAT
        RGBA32F => (24, true),                         // R32G32B32A32_FLOAT
        RG32F => (22, true),                           // R32G32_FLOAT
        R32F => (21, true),                            // R32_FLOAT
        R8_UNORM => (81, false),                       // R8_UNORM
        RG8_UNORM => (82, false),                      // R8G8_UNORM
        RGB565 => (309, false),                        // B5G6R5_UNORM
        RGBA4 => (307, false),                         // A4B4G4R4_UNORM
        RGB5A1 | BGR5A1 => (301, false),               // A1B5G5R5_UNORM
        BGR10A2_UNORM | RGB10A2_UNORM => (114, false), // R10G10B10A2_UNORM
        RG11B10F => (124, false),                      // R11G11B10_FLOAT
        RGBA8_SRGB | BGRA8_SRGB => (346, false),       // R8G8B8A8_SRGB
        RG16_UINT => (46, true),                       // R16G16_UINT
        R8_SINT => (77, true),                         // R8_SINT
        RG8_UINT => (74, true),                        // R8G8_UINT
        RG8_SINT => (78, true),                        // R8G8_SINT
        RGBA8_UINT => (76, true),                      // R8G8B8A8_UINT
        RGBA8_SINT => (80, true),                      // R8G8B8A8_SINT
        R16_UINT => (45, true),                        // R16_UINT
        R16_SINT => (49, true),                        // R16_SINT
        RG16_SINT => (50, true),                       // R16G16_SINT
        RGBA16_UINT => (48, true),                     // R16G16B16A16_UINT
        RGBA16_SINT => (52, true),                     // R16G16B16A16_SINT
        R32_SINT => (17, true),                        // R32_SINT
        RG32_UINT => (14, true),                       // R32G32_UINT
        RG32_SINT => (18, true),                       // R32G32_SINT
        RGBA32_UINT => (16, true),                     // R32G32B32A32_UINT
        RGBA32_SINT => (20, true),                     // R32G32B32A32_SINT
        RGB10A2_UINT => (112, true),                   // R10G10B10A2_UINT
        R16_UNORM => (57, true),                       // R16_UNORM
        RG16_UNORM => (58, true),                      // R16G16_UNORM
        RGBA16_UNORM => (60, true),                    // R16G16B16A16_UNORM
        R16_SNORM => (61, true),                       // R16_SNORM
        RG16_SNORM => (62, true),                      // R16G16_SNORM
        RGBA16_SNORM => (64, true),                    // R16G16B16A16_SNORM
        R8_SNORM => (85, true),                        // R8_SNORM
        RG8_SNORM => (86, true),                       // R8G8_SNORM
        RGBA8_SNORM => (88, true),                     // R8G8B8A8_SNORM
        RGB9E5 => (367, true),                         // R9G9B9E5_FLOAT
        BGR10_XR | R32_UINT => (13, true),             // R32_UINT
        R8_UINT => (73, true),                         // R8_UINT
        _ => (84, false),                              // R8G8B8A8_UNORM
    }
}

impl Targets<'_> {
    fn clamp_mask(&self) -> u8 {
        self.formats
            .iter()
            .take(8)
            .enumerate()
            .fold(0, |mask, (i, &fmt)| {
                mask | (u8::from(fmt == RGB10A2_UINT) << i)
            })
    }

    fn key(&self, written: u64, samples: &Samples) -> FragmentKey {
        // MTLLogicOperation + 1 to pipe_logicop. Zero means COPY, since a
        // zero-initialized V3D key would clear the target instead.
        const LOGIC: [u32; 17] = [12, 0, 15, 12, 3, 10, 5, 8, 7, 14, 1, 6, 9, 4, 2, 13, 11];
        let colors = (written >> 4) as u8; // FRAG_RESULT_DATA0
        let mut key = FragmentKey {
            base: BaseKey {
                samplers: self.mask,
                last_geometry: true,
                ..BaseKey::default()
            },
            points: samples.points,
            msaa: samples.msaa,
            coverage: samples.msaa && samples.alpha_to_coverage,
            // For multiple outputs or software blend only target zero is
            // modified, in NIR. The compiler flag affects all attachments.
            alpha_to_one: samples.alpha_to_one && !samples.software_blend && colors & !1 == 0,
            clip: ((1u32 << samples.clip_distances.min(8)) - 1) as u8,
            logic_op: LOGIC
                .get(samples.logic_op as usize)
                .copied()
                .unwrap_or(LOGIC[0]),
            ..FragmentKey::default()
        };
        if self.formats.is_empty() {
            let planes = if self.mode == Target::Xr10 { 3 } else { 1 };
            if !self.depth_only && written != 0 {
                key.colors = planes;
            }
            key.swap = u8::from(self.swap);
            let format = if self.mode == Target::Rgba {
                RGBA8_UNORM
            } else {
                R32_UINT
            };
            key.formats[0] = ColorFormat::new(pipe_format(format).0);
            if self.mode != Target::Rgba {
                key.f32_color = planes;
            }
            if self.mode == Target::Xr10 {
                key.formats[1] = ColorFormat::new(pipe_format(R8_UINT).0);
            }
            return key;
        }
        key.software_blend = samples.software_blend;
        for (i, &format) in self.formats.iter().take(8).enumerate() {
            let bit = 1 << i;
            let (pipe, wide) = pipe_format(format);
            key.formats[i] = ColorFormat::new(pipe);
            key.colors |= colors & bit;
            // Avoid double rounding UNorm8 through half precision.
            if wide || matches!(format, RGBA8_UNORM | BGRA8_UNORM | R8_UNORM | RG8_UNORM) {
                key.f32_color |= bit;
            }
            if matches!(format, R16_UNORM..=RGBA8_SNORM | RGB9E5) {
                key.norm16 |= bit;
            }
            if matches!(format, R16_SNORM..=RGBA8_SNORM) {
                key.snorm |= bit;
            }
            if samples.software_blend {
                let b = samples.blend[i];
                key.blend[i] =
                    [b.op_rgb, b.src_rgb, b.dst_rgb, b.op_a, b.src_a, b.dst_a].map(u32::from);
            }
        }
        key
    }
}

#[repr(C)]
#[derive(Default)]
struct Vpm {
    as_: u32,
    vc: u32,
    gs: u32,
    gd: u32,
    gv: u32,
    ve: u32,
    gs_width: u32,
}

impl RenderPipeline {
    fn configure(&mut self, bin: Vpm, render: Vpm) {
        self.vpm_bin_as = bin.as_;
        self.vpm_bin_vc = bin.vc;
        self.vpm_bin_ve = bin.ve;
        self.vpm_bin_gs_width = bin.gs_width;
        self.vpm_bin_gd = bin.gd;
        self.vpm_bin_gv = bin.gv;
        self.vpm_as = render.as_;
        self.vpm_vc = render.vc;
        self.vpm_ve = render.ve;
        self.vpm_gs_width = render.gs_width;
        self.vpm_gd = render.gd;
        self.vpm_gv = render.gv;
    }
}

const _: () = {
    assert!(size_of::<Shader>() == 32 && align_of::<Shader>() == 8);
    assert!(offset_of!(Shader, bo) == 8 && offset_of!(Shader, prog_data) == 24);
    assert!(size_of::<RenderPipeline>() == 256 && align_of::<RenderPipeline>() == 8);
    assert!(offset_of!(RenderPipeline, spill_bo) == 120);
    assert!(offset_of!(RenderPipeline, gs_bin) == 168);
    assert!(size_of::<ComputePipeline>() == 64 && align_of::<ComputePipeline>() == 8);
    assert!(offset_of!(ComputePipeline, spill_bo) == 48);
    assert!(size_of::<Inputs>() == 72 && size_of::<Samples>() == 55);
    assert!(size_of::<Vpm>() == 28);
    assert!(size_of::<BaseKey>() == 12 && size_of::<VertexKey>() == 88);
    assert!(size_of::<GeometryKey>() == 80 && size_of::<FragmentKey>() == 296);
    assert!(align_of::<FragmentKey>() == 4);
    assert!(offset_of!(FragmentKey, formats) == 28 && offset_of!(FragmentKey, logic_op) == 284);
    assert!(offset_of!(VertexKey, coord) == 84 && offset_of!(GeometryKey, coord) == 77);
};

#[cfg(native_device_test)]
mod tests;
