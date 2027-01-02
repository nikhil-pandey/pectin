//! Draws, uniform streams and buffer residency from mfv3d_job.c. Adapted from
//! Mesa 26.3.2 src/gallium/drivers/v3d/v3dx_draw.c and
//! src/broadcom/vulkan/v3dvx_cmd_buffer.c. Copyright © 2014-2017 Broadcom
//! and © 2021 Raspberry Pi Ltd. MIT, see third_party/licenses/mesa.txt.

mod binning;
#[cfg(native_command_list)]
#[path = "../command_list/draw.rs"]
mod command_list;
#[cfg(native_device_test)]
#[path = "../device_test/draw_inputs.rs"]
pub(crate) mod fixture;
mod records;

use super::Surface;
use super::pack::Commands;
use super::render::Job;
use super::texture::{Offsets, TextureBinding};
use super::uniform::*;
use crate::abi::{Buffer, FragmentData, GeometryData, MAX_JOB_BOS, VertexData};
use crate::shader::RenderPipeline;
use core::mem::{align_of, offset_of, size_of};

pub(crate) const MAX_TEXTURES: usize = 24;

#[repr(C)]
#[derive(Default)]
pub struct VertexBuffer {
    pub bo: *mut Buffer,
    pub offset: u32,
    pub stride: u32,
}

#[repr(C)]
#[derive(Debug, Default, PartialEq, Eq)]
pub struct StencilFace {
    pub func: u8,
    pub fail_op: u8,
    pub depth_fail_op: u8,
    pub pass_op: u8,
    pub compare_mask: u8,
    pub write_mask: u8,
    pub reference: u8,
}

#[repr(C)]
#[derive(Default)]
struct Blend {
    src_rgb: u8,
    dst_rgb: u8,
    mode_rgb: u8,
    src_a: u8,
    dst_a: u8,
    mode_a: u8,
}

#[repr(C)]
pub struct Target {
    blend: bool,
    factors: Blend,
    write_mask: u8,
}

#[repr(C)]
#[derive(Default)]
pub struct Draw {
    pub(crate) pipeline: *const RenderPipeline,
    pub vb: VertexBuffer,
    pub attr_offsets: [u32; 16],
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub(crate) ubo_bo: [*mut Buffer; 8],
    pub(crate) ubo_offset: [u32; 8],
    pub(crate) textures: [TextureBinding; MAX_TEXTURES],
    pub num_textures: u32,
    pub vp_x: f32,
    pub vp_y: f32,
    pub vp_w: f32,
    pub vp_h: f32,
    pub has_scissor: bool,
    pub sc_x0: u32,
    pub sc_y0: u32,
    pub sc_x1: u32,
    pub sc_y1: u32,
    blend_custom: bool,
    factors: Blend,
    write_disable: u8,
    pub depth_enable: bool,
    pub depth_write: bool,
    pub depth_func: u8,
    pub depth_clamp: bool,
    pub depth_bias_enable: bool,
    pub depth_bias_factor: f32,
    pub depth_bias_units: f32,
    pub depth_bias_limit: f32,
    pub depth_bounds_enable: bool,
    pub depth_bounds_min: f32,
    pub depth_bounds_max: f32,
    pub vp_zmin: f32,
    pub vp_zmax: f32,
    pub stencil_enable: bool,
    pub stencil_two_sided: bool,
    pub stencil_front: StencilFace,
    pub stencil_back: StencilFace,
    pub cull_mode: u8,
    pub front_ccw: bool,
    pub prim_type: u8,
    pub point_size: f32,
    pub line_width: f32,
    pub wireframe: bool,
    pub wirepoints: bool,
    pub opengl_depth: bool,
    pub has_sample_mask: bool,
    pub sample_mask: u8,
    pub sample_coverage: f32,
    pub index_bo: *mut Buffer,
    pub index_offset: u32,
    pub index_buffer_size: u32,
    pub index_type: u8,
    pub primitive_restart: bool,
    pub provoking_first: bool,
    pub base_vertex: i32,
    pub instance_count: u32,
    pub first_instance: u32,
    pub extra_vbs: [VertexBuffer; 4],
    pub attr_vb: [u8; 16],
    pub attr_type: [u8; 16],
    pub attr_divisor: [u32; 16],
    pub rt: *const Target,
    pub ubos: *const *mut Buffer,
    pub ubo_offsets: *const u32,
    pub ubo_count: u32,
    pub has_blend_color: bool,
    pub blend_color: [f32; 4],
    pub used: *const *mut Buffer,
    pub used_count: u32,
    pub(crate) counter_bo: *mut Buffer,
    pub(crate) counter_offset: u32,
}

#[cfg(not(test))]
impl Draw {
    /// The compiler keeps the selected program alive through encoding.
    /// Setting this pointer does not borrow the rest of the variant.
    pub fn set_pipeline(&mut self, pipeline: *const crate::shader::ffi::RenderStorage) {
        self.pipeline = pipeline.cast();
    }

    /// A failed shadow acquisition clears just the surface. The remaining
    /// binding fields are initialized only for a successful selection.
    pub fn bind_texture(
        &mut self,
        slot: usize,
        surface: *const Surface,
        state: &super::texture::SamplerState,
    ) {
        let binding = &mut self.textures[slot];
        if surface.is_null() {
            binding.surface = surface;
        } else {
            binding.bind(surface, state);
        }
    }
}

#[cfg(all(feature = "diagnostic", not(test)))]
impl Draw {
    /// Translate the standalone tool's two-attribute draws to mfv3d.h.
    pub(crate) fn diagnostic(input: &crate::diagnostic::Draw<'_>) -> Self {
        // mf_compare, mf_stencil_op and mf_cull_mode in mfv3d.h.
        const LESS: u8 = 1;
        const EQUAL: u8 = 2;
        const ALWAYS: u8 = 7;
        const KEEP: u8 = 1;
        const REPLACE: u8 = 2;
        const CULL_BACK: u8 = 2;

        let mut draw = Self {
            pipeline: input.pipe.raw.as_ptr(),
            vb: VertexBuffer {
                bo: input.vertices.raw(),
                stride: input.stride,
                offset: 0,
            },
            first_vertex: input.first,
            vertex_count: input.count,
            vp_w: input.size[0] as f32,
            vp_h: input.size[1] as f32,
            ..Self::default()
        };
        draw.attr_offsets[1] = input.offset;
        if let Some(texture) = input.texture {
            draw.num_textures = 1;
            draw.textures[0].surface = texture.image();
            draw.textures[0].linear_filter = input.linear;
            draw.textures[0].clamp_to_edge = true;
            if let Some(ubo) = input.uniform {
                draw.ubo_bo[1] = ubo.raw();
            }
        }
        if let Some(index) = input.index {
            draw.cull_mode = CULL_BACK;
            draw.front_ccw = index.ccw;
            draw.index_bo = index.buffer.raw();
            draw.index_buffer_size = index.bytes;
            draw.index_type = u8::from(index.wide); // MF_INDEX_U16 = 0, MF_INDEX_U32 = 1
            draw.base_vertex = index.base;
        }
        if let Some(depth) = input.depth {
            draw.depth_enable = true;
            draw.depth_write = depth.write;
            draw.depth_func = if depth.always { ALWAYS } else { LESS };
        }
        if let Some(stencil) = input.stencil {
            draw.stencil_enable = true;
            draw.stencil_front = StencilFace {
                func: if stencil.replace { ALWAYS } else { EQUAL },
                fail_op: KEEP,
                depth_fail_op: KEEP,
                pass_op: if stencil.replace { REPLACE } else { KEEP },
                compare_mask: 0xff,
                write_mask: if stencil.replace { 0xff } else { 0 },
                reference: stencil.reference,
            };
        }
        draw
    }
}

// The draw retains each attached Mesa program until encoding finishes.
pub(crate) struct DrawInfo<'a> {
    pub granularity: f32,
    pub cs: &'a VertexData,
    pub vs: &'a VertexData,
    pub fs: &'a FragmentData,
    pub geometry: Option<(&'a GeometryData, &'a GeometryData)>,
}

const _: () = {
    assert!(size_of::<VertexBuffer>() == 16 && align_of::<VertexBuffer>() == 8);
    assert!(offset_of!(VertexBuffer, bo) == 0 && offset_of!(VertexBuffer, offset) == 8);
    assert!(offset_of!(VertexBuffer, stride) == 12);
    assert!(size_of::<Target>() == 8);
    assert!(size_of::<StencilFace>() == 7 && size_of::<Blend>() == 6);
    assert!(size_of::<Draw>() == 1360 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, vb) == 8 && offset_of!(Draw, first_vertex) == 88);
    assert!(offset_of!(Draw, ubo_bo) == 96 && offset_of!(Draw, ubo_offset) == 160);
    assert!(offset_of!(Draw, textures) == 192 && offset_of!(Draw, num_textures) == 960);
    assert!(offset_of!(Draw, vp_x) == 964 && offset_of!(Draw, sc_x0) == 984);
    assert!(offset_of!(Draw, blend_custom) == 1000 && offset_of!(Draw, depth_enable) == 1008);
    assert!(offset_of!(Draw, depth_bias_factor) == 1016 && offset_of!(Draw, vp_zmin) == 1040);
    assert!(offset_of!(Draw, stencil_front) == 1050 && offset_of!(Draw, prim_type) == 1066);
    assert!(offset_of!(Draw, sample_coverage) == 1084 && offset_of!(Draw, index_bo) == 1088);
    assert!(offset_of!(Draw, base_vertex) == 1108 && offset_of!(Draw, extra_vbs) == 1120);
    assert!(offset_of!(Draw, attr_vb) == 1184 && offset_of!(Draw, attr_divisor) == 1216);
    assert!(offset_of!(Draw, rt) == 1280 && offset_of!(Draw, ubos) == 1288);
    assert!(offset_of!(Draw, ubo_count) == 1304 && offset_of!(Draw, blend_color) == 1312);
    assert!(offset_of!(Draw, used) == 1328 && offset_of!(Draw, counter_bo) == 1344);
    assert!(offset_of!(Draw, counter_offset) == 1352);
};

#[derive(Default, Copy, Clone)]
pub(crate) struct Resource {
    // Identity only. Aliases with a nonzero handle count as one allocation.
    pub bo: *mut Buffer,
    pub handle: u32,
    pub address: u32,
    pub size: u32,
}

impl Resource {
    fn present(self) -> bool {
        !self.bo.is_null()
    }

    fn in_list(self, list: &[Self]) -> bool {
        list.iter()
            .any(|other| self.bo == other.bo || (self.handle != 0 && self.handle == other.handle))
    }
}

pub(crate) struct Buffers {
    pub entries: [Resource; MAX_JOB_BOS],
    pub count: usize,
    pub failed: bool,
}

impl Buffers {
    fn add(&mut self, buffer: Resource) -> u32 {
        if buffer.present() && !buffer.in_list(&self.entries[..self.count]) {
            if let Some(slot) = self.entries.get_mut(self.count) {
                *slot = buffer;
                self.count += 1;
            } else {
                self.failed = true;
            }
        }
        buffer.address
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Program<'a> {
    pub code: Resource,
    pub kinds: &'a [u32],
    pub data: &'a [u32],
    pub threads: u8,
    pub single_seg: bool,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Texture {
    pub surface: Surface,
    pub buffer: Resource,
}

pub(crate) struct Inputs<'a> {
    pub draw: &'a Draw,
    pub pipeline: &'a RenderPipeline,
    pub cs: Program<'a>,
    pub vs: Program<'a>,
    pub fs: Program<'a>,
    pub gs_bin: Program<'a>,
    pub gs: Program<'a>,
    pub vertex: [Resource; 5],
    pub textures: &'a [Texture],
    pub spill: Resource,
    pub index: Resource,
    pub counter: Resource,
    pub ubo: &'a dyn Fn(usize) -> Resource,
    pub used: &'a dyn Fn(usize) -> Resource,
}

pub(crate) enum Error {
    Invalid,
    MissingUbo(u32),
    MissingSsbo(u32),
    Unsupported(u32, u32),
}

const TRIANGLE_STRIP: u8 = 1;
const TRIANGLE_FAN: u8 = 2;
const LINES: u8 = 3;
const LINE_STRIP: u8 = 4;
const POINTS: u8 = 5;

impl Draw {
    pub(crate) fn compatible(&self, p: &RenderPipeline, job: &Job) -> bool {
        p.msaa == job.msaa && (!p.has_gs || self.geometry_class() == p.gs_prim)
    }

    fn geometry_class(&self) -> u8 {
        match self.prim_type {
            POINTS => 0,
            LINES | LINE_STRIP => 1,
            TRIANGLE_STRIP => 3,
            _ => 2,
        }
    }

    pub(crate) fn slot(&self, attr: usize) -> usize {
        match self.attr_vb[attr] {
            slot @ 1..=4 => slot as usize,
            _ => 0,
        }
    }
}

struct Viewport {
    scale_x: f32,
    scale_y: f32,
    scale_z: f32,
    zmin: f32,
    zmax: f32,
}

impl Viewport {
    fn new(d: &Draw) -> Self {
        let (zmin, zmax) = if d.vp_zmin == 0.0 && d.vp_zmax == 0.0 {
            (0.0, 1.0)
        } else {
            (d.vp_zmin, d.vp_zmax)
        };
        Self {
            scale_x: d.vp_w * 0.5,
            // Metal's NDC has +Y up. The framebuffer has +Y down.
            scale_y: -d.vp_h * 0.5,
            scale_z: zmax - zmin,
            zmin,
            zmax,
        }
    }
}

impl Inputs<'_> {
    fn uniform_buffer(&self, kind: u32, data: u32) -> Resource {
        let slot = match kind {
            SPILL_OFFSET => return self.spill,
            // A vertex shader's device buffer uses its general UBO slot.
            SSBO_OFFSET if data < self.draw.ubo_count => data,
            // Unit zero is reserved for push constants. Other units count from one.
            UBO_ADDR if data >> 24 != 0 => (data >> 24) - 1,
            _ => return Resource::default(),
        };
        (self.ubo)(slot as usize)
    }

    pub(crate) fn new_buffers(&self, buffers: &Buffers) -> u32 {
        // The preflight list is larger than the job's. Preserve the original
        // 160-entry limit on deduplication, including oversize draws.
        let mut seen = [Resource::default(); 160];
        let mut count = 0;
        let mut fresh = 0u32;
        let mut note = |buffer: Resource| {
            if buffer.present()
                && !buffer.in_list(&buffers.entries[..buffers.count])
                && !buffer.in_list(&seen[..count])
            {
                if let Some(slot) = seen.get_mut(count) {
                    *slot = buffer;
                    count += 1;
                }
                fresh = fresh.wrapping_add(1);
            }
        };
        for program in [self.cs, self.vs, self.fs, self.gs_bin, self.gs] {
            note(program.code);
            for (&kind, &data) in program.kinds.iter().zip(program.data) {
                note(self.uniform_buffer(kind, data));
            }
        }
        for texture in self.textures {
            note(texture.buffer);
        }
        for i in 0..self.pipeline.num_vattrs as usize {
            note(self.vertex[self.draw.slot(i)]);
        }
        note(self.vertex[0]);
        note(self.index);
        for i in 0..self.draw.used_count as usize {
            note((self.used)(i));
        }
        note(self.counter);
        fresh
    }
}

pub(crate) struct Encoder<'a> {
    pub inputs: &'a Inputs<'a>,
    pub info: &'a DrawInfo<'a>,
    pub targets: Option<&'a [Target]>,
    pub indirect_base: u32,
    pub draw_index: bool,
    pub layers: u32,
}

impl Encoder<'_> {
    fn uniforms(
        &self,
        program: Program<'_>,
        commands: &mut Commands<'_>,
        buffers: &mut Buffers,
        textures: &[Offsets],
        viewport: &Viewport,
    ) -> Result<u32, Error> {
        let input = self.inputs;
        let pad = commands.offset.wrapping_neg() & 3;
        commands.emit(&[0; 3][..pad]);
        let address = self.indirect_base.wrapping_add(commands.offset as u32);
        for (&kind, &data) in program.kinds.iter().zip(program.data) {
            let unit = (data >> 24) as usize;
            let offset = data & 0x00ff_ffff;
            let word = match kind {
                CONSTANT => data,
                BLEND_CONSTANT_R..=BLEND_CONSTANT_A => {
                    input.draw.blend_color[(kind - BLEND_CONSTANT_R) as usize].to_bits()
                }
                VIEWPORT_X_SCALE => (viewport.scale_x * self.info.granularity).to_bits(),
                VIEWPORT_Y_SCALE => (viewport.scale_y * self.info.granularity).to_bits(),
                VIEWPORT_Z_OFFSET => viewport.zmin.to_bits(),
                VIEWPORT_Z_SCALE => viewport.scale_z.to_bits(),
                SSBO_OFFSET | UBO_ADDR | SPILL_OFFSET => {
                    let buffer = input.uniform_buffer(kind, data);
                    if !buffer.present() {
                        return Err(match kind {
                            SSBO_OFFSET => Error::MissingSsbo(data),
                            UBO_ADDR => Error::MissingUbo((unit as u32).wrapping_sub(1)),
                            _ => Error::Invalid,
                        });
                    }
                    let base = buffers.add(buffer);
                    if kind == UBO_ADDR {
                        base.wrapping_add(offset)
                    } else {
                        base
                    }
                }
                TMU_CONFIG_P0 | TMU_CONFIG_P1 => {
                    let state = textures.get(unit).ok_or(Error::Invalid)?;
                    let address = if kind == TMU_CONFIG_P0 {
                        state.texture
                    } else {
                        state.sampler
                    };
                    self.indirect_base.wrapping_add(address | offset)
                }
                TEXTURE_WIDTH | TEXTURE_HEIGHT => {
                    let surface = input.textures.get(unit).ok_or(Error::Invalid)?.surface;
                    if kind == TEXTURE_WIDTH {
                        surface.width
                    } else {
                        surface.height
                    }
                }
                TEXTURE_DEPTH | TEXTURE_ARRAY_SIZE | TEXTURE_LEVELS | TEXTURE_SAMPLES => 1,
                TEXTURE_FIRST_LEVEL => 0,
                LINE_WIDTH | AA_LINE_WIDTH => 1.0f32.to_bits(),
                FB_LAYERS => self.layers.max(1),
                SPILL_SIZE_PER_THREAD => input.pipeline.spill_size_per_thread,
                _ => return Err(Error::Unsupported(kind, data)),
            };
            commands.emit(&word.to_le_bytes());
        }
        if commands.failed || buffers.failed {
            return Err(Error::Invalid);
        }
        Ok(address)
    }

    pub(crate) fn encode(
        &self,
        job: &mut Job,
        buffers: &mut Buffers,
        indirect: &mut Commands<'_>,
        bcl: &mut Commands<'_>,
    ) -> Result<(), Error> {
        let input = self.inputs;
        let info = self.info;
        // One bit describes both layouts. Only the last geometry stage
        // determines whether point size is in the shaded vertex data.
        let (bin, render) = if let Some((bin, render)) = info.geometry {
            (bin.writes_psiz != 0, render.writes_psiz != 0)
        } else {
            (info.cs.writes_psiz != 0, info.vs.writes_psiz != 0)
        };
        if bin != render {
            job.failed = true;
            return Err(Error::Invalid);
        }
        let viewport = Viewport::new(input.draw);
        let mut offsets = [Offsets::default(); MAX_TEXTURES];
        let textures = &mut offsets[..input.textures.len()];
        for (i, texture) in input.textures.iter().enumerate() {
            if !texture.buffer.present() {
                return Err(Error::Invalid);
            }
            let address = buffers
                .add(texture.buffer)
                .wrapping_add(texture.surface.offset);
            textures[i] = input.draw.textures[i].emit(indirect, &texture.surface, address);
        }
        let mut stream = |prog| self.uniforms(prog, indirect, buffers, textures, &viewport);
        let fs = stream(input.fs)?;
        let vs = stream(input.vs)?;
        let cs = stream(input.cs)?;
        let geometry = if let Some((_, gs)) = info.geometry {
            let render = stream(input.gs)?;
            let bin = stream(input.gs_bin)?;
            Some(([bin, render], gs.num_invocations))
        } else {
            None
        };
        let record = self.indirect_base.wrapping_add(indirect.align_state());
        if let Some((streams, instances)) = geometry {
            self.geometry(indirect, buffers, streams, instances);
        }
        self.shader(indirect, buffers, [fs, vs, cs], render);
        self.attributes(indirect, buffers);
        buffers.add(input.vertex[0]);
        for i in 0..input.draw.used_count as usize {
            buffers.add((input.used)(i));
        }
        self.binning(job, bcl, buffers, &viewport, record);
        job.draw_count = job.draw_count.wrapping_add(1);
        Ok(())
    }
}
