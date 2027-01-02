//! Coordinate WindowServer draws across target switches and slot changes.
//! The native caller retains the lock, all mappings and the recording job.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use crate::compositor::{self, RGBA16F, XR10, XR10_1P, XR10_2P};
use crate::geometry::Rect;
use crate::params::STRIDE;
use crate::picture;
use crate::pipeline::Pipeline;
use crate::rings::{Reservation, Usage};
use crate::schedule::Pending;
use crate::stage::{self, Raster};
use crate::storage::{self, Handle, Stage, StreamBuffers};
use crate::validation::Surface;
use core::ffi::CStr;
use core::mem::MaybeUninit;

pub(crate) const VERTEX_BYTES: u32 = 40;
// Space required for either an ordinary draw or the scanout conversion.
pub(crate) const BCL_BYTES: u32 = 1024;
pub(crate) const INDIRECT_BYTES: u32 = 4096;
const BLUR_BIT: u32 = 1 << stage::BLUR;

#[repr(C)]
#[derive(Default)]
pub struct Inputs {
    pub(crate) stages: [Stage; 2],
    pub(crate) hits: [bool; 2],
    pub(crate) big_miss: bool,
    pub(crate) reservation: Reservation,
}

impl Inputs {
    // Validate one texture at a time. A rejected first input must not inspect
    // any inactive fields of a later input or change its decline reason.
    pub fn prepare(
        &mut self,
        slot: u32,
        src: Surface,
        op: i32,
        target: u32,
    ) -> Result<(), &'static CStr> {
        src.texture(op, slot as i32, target)?;
        let Some(image) = src.cpu_image() else {
            return Ok(());
        };
        let have_big = self.stages.iter().any(|s| s.kind == storage::CACHE);
        let stage = storage::stage(image, have_big);
        match stage.kind {
            storage::RING | storage::CACHE => self.stages[slot as usize] = stage,
            storage::CONFLICT => return Err(c"two-big-tex"),
            _ => return Err(c"tex-too-big"),
        }
        Ok(())
    }

    // Include hits in the fresh-batch total. After a flush the old batch's
    // staged textures can no longer be reused.
    pub fn reserve(&mut self) -> bool {
        let mut reservation = Reservation::default();
        for (stage, hit) in self.stages.iter().zip(self.hits) {
            match stage.kind {
                storage::RING => reservation = reservation.add(stage.bytes, hit),
                storage::CACHE => self.big_miss = !hit,
                _ => {}
            }
        }
        self.reservation = reservation;
        reservation.fits()
    }
}

#[repr(C)]
pub struct Plan {
    picture_key: u64,
    pub(crate) pipeline_key: u64,
    pub(crate) vertex_bytes: u32,
    pub(crate) param_bytes: u32,
    pub(crate) tiled: bool,
    pub(crate) opaque: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct Room {
    usage: Usage,
    pub(crate) streams: StreamBuffers,
    pub count: u32,
    pub(crate) foreign: u32,
    pub active: bool,
    pub(crate) second_store: bool,
    pub(crate) copy: bool,
    cache_used: bool,
    pub(crate) commands_fit: bool,
}

impl Room {
    // Copy the recording before querying native job storage. An inactive
    // recording has no usable streams, but may still require a cache drain.
    pub(crate) fn snapshot(state: &crate::order::State<'_>) -> Self {
        let open = &state.open;
        let mut room = Self {
            active: open.active,
            cache_used: *state.cache,
            ..Self::default()
        };
        if room.active {
            room.usage = Usage::new(open.progress.stream_bytes(), open.small, open.large);
        }
        room
    }

    // A scanout conversion has no sampled textures and consumes no foreign
    // wrappers. It needs a draw slot in the current batch and cannot flush it.
    pub(crate) fn conversion(&self, buffers: &[Handle]) -> Option<storage::Selected> {
        let vertices = 6 * VERTEX_BYTES;
        let params = STRIDE as u32;
        if !self.active
            || self.usage.streams_full(vertices, params)
            || !self.commands_fit
            || !self.streams.fits(buffers, self.usage, vertices, params)
        {
            return None;
        }
        Some(self.streams.select(self.usage, vertices, params))
    }
}

#[repr(u32)]
pub enum Action {
    Continue,
    Queue,
    Drain,
}

impl Plan {
    pub fn new(
        pipeline: &Pipeline,
        raster: &Raster,
        textures: u64,
        blocks: u32,
        unbounded: bool,
        cropped: bool,
        prior_ops: u32,
    ) -> Self {
        let tiled = pipeline.op == stage::BLUR && cropped && prior_ops & BLUR_BIT == 0;
        let unbounded = pipeline.target == RGBA16F && unbounded;
        let picture_key = pipeline.key();
        let pipeline_key =
            picture_key | textures | u64::from(unbounded) << 44 | u64::from(tiled) << 46;
        // Full tile coverage needs a write to every channel, no fragment
        // discard, and no dependence on the previous destination.
        let opaque = raster.hardware_blend == 0
            && raster.shader_blend == 0
            && raster.disabled == 0
            && !matches!(pipeline.target, XR10 | XR10_1P | XR10_2P)
            && matches!(pipeline.op, stage::COLOR | stage::IMG | stage::COPY_CLAMP)
            && !pipeline.inputs.contains(&(stage::DST as u32));
        Self {
            picture_key,
            pipeline_key,
            vertex_bytes: raster.triangles * 3 * VERTEX_BYTES,
            param_bytes: (blocks + 1) * STRIDE as u32,
            tiled,
            opaque,
        }
    }

    pub fn action(
        &self,
        inputs: &Inputs,
        batch: &Room,
        readers: &Pending,
        buffers: &[Handle],
    ) -> Action {
        if storage::drain_cache(inputs.big_miss, batch.cache_used, readers) {
            return Action::Drain;
        }
        if batch.active
            && (batch.second_store
                || batch.copy
                || batch.usage.full(
                    inputs.reservation,
                    self.vertex_bytes,
                    self.param_bytes,
                    batch.foreign,
                )
                || !batch.commands_fit
                || !batch
                    .streams
                    .fits(buffers, batch.usage, self.vertex_bytes, self.param_bytes))
        {
            return Action::Queue;
        }
        Action::Continue
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Bindings {
    pub(crate) pipeline: Handle,
    pub(crate) vertex: Handle,
    pub(crate) params: Handle,
    pub(crate) textures: [Handle; 2],
    pub(crate) tiled: Handle,
    pub(crate) vertex_offset: u32,
    pub(crate) param_offset: u32,
    pub(crate) texture_offsets: [u32; 2],
    pub(crate) count: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) clip: Rect,
}

impl Bindings {
    pub(crate) fn scanout(
        pipeline: Handle,
        streams: storage::Selected,
        vertex_offset: u32,
        width: u32,
        height: u32,
    ) -> Self {
        Self {
            pipeline,
            vertex: streams.vertex,
            params: streams.params,
            vertex_offset,
            param_offset: streams.param_offset,
            count: 6,
            width,
            height,
            ..Self::default()
        }
    }
}

// Only the 2D prefix of mf_draw is needed. The caller zeroes the whole
// record. Keep the unused samplers and the general 3D fields untouched.
#[repr(C)]
pub struct Record {
    pipeline: Handle,
    vertex: Handle,
    vertex_offset: u32,
    stride: u32,
    attributes: [u32; 16],
    first: u32,
    count: u32,
    uniforms: [Handle; 8],
    offsets: [u32; 8],
    tiled: Handle,
    linear: bool,
    clamp: bool,
    unused_samplers: [u8; 758],
    texture_count: u32,
    viewport: [f32; 4],
    has_scissor: bool,
    scissor: [u32; 4],
    custom: bool,
    factors: [u8; 6],
    disabled: u8,
}

impl Record {
    pub fn write(&mut self, b: &Bindings, raster: Option<&Raster>) {
        self.pipeline = b.pipeline;
        self.vertex = b.vertex;
        self.stride = VERTEX_BYTES;
        self.attributes[..3].copy_from_slice(&[0, 8, 24]);
        self.first = b.vertex_offset / VERTEX_BYTES;
        self.count = b.count;
        // Unit zero is reserved for plain uniforms. Texture t uses UBO 2+t.
        self.uniforms[1] = b.params;
        self.offsets[1] = b.param_offset;
        self.uniforms[2..4].copy_from_slice(&b.textures);
        self.offsets[2..4].copy_from_slice(&b.texture_offsets);
        if b.tiled.is_some() {
            self.tiled = b.tiled;
            self.texture_count = 1;
            self.linear = true;
            self.clamp = true;
        }
        self.viewport = [0.0, 0.0, b.width as f32, b.height as f32];
        self.has_scissor = true;
        if let Some(raster) = raster {
            let rect = b.clip;
            self.scissor = [rect.x0, rect.y0, rect.x1, rect.y1].map(|v| v as u32);
            self.disabled = raster.disabled as u8;
            if raster.custom != 0 {
                self.custom = true;
                self.factors = raster.factors.map(|v| v as u8);
            }
        } else {
            // The one-pass presentation copy covers the whole target.
            self.scissor = [0, 0, b.width, b.height];
        }
    }

    pub fn vertex_bytes(&self) -> usize {
        self.count as usize * VERTEX_BYTES as usize
    }
}

#[repr(C)]
#[derive(Default)]
#[cfg_attr(test, derive(Clone))]
pub struct Progress {
    vertex_bytes: u32,
    param_bytes: u32,
    pub(crate) draws: u32,
    pub(crate) ops: u32,
}

impl Progress {
    pub(crate) fn stream_bytes(&self) -> (u32, u32) {
        (self.vertex_bytes, self.param_bytes)
    }

    pub(crate) fn add_part(&mut self, draws: u32) {
        self.draws = self.draws.wrapping_add(draws);
        self.ops |= 1 << 30;
    }

    pub(crate) fn copy_tiles(&mut self, standalone: bool) {
        if standalone {
            self.draws = 1;
        }
        self.ops |= 1 << 31;
    }

    // Clipping and invalid vertices can reduce the vertex count from the
    // reservation. Advance by the emitted count only after encoding succeeds.
    pub fn record(&mut self, op: u32, vertices: u32, params: u32) -> bool {
        let first_blur = op == stage::BLUR as u32 && self.ops & BLUR_BIT == 0;
        self.vertex_bytes = self
            .vertex_bytes
            .wrapping_add(vertices.wrapping_mul(VERTEX_BYTES));
        self.param_bytes = self.param_bytes.wrapping_add(params);
        self.draws = self.draws.wrapping_add(1);
        self.ops |= 1 << (op & 31);
        first_blur
    }
}

pub fn blur_reach(offsets: &[[f32; 2]], width: u32, height: u32) -> i32 {
    let mut reach = 0.0_f32;
    for &[x, y] in offsets {
        let ox = x.abs() * width as f32;
        let oy = y.abs() * height as f32;
        reach = reach.max(ox.max(oy));
    }
    (reach + 0.5) as i32
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub(crate) generation: u64,
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub pitch: u32,
    pub(crate) width: u32,
    pub height: u32,
    pub(crate) format: i32,
    pub(crate) clean: bool,
    pub(crate) cached: bool,
}

pub type Bytes<'a> = &'a [MaybeUninit<u8>];

pub struct Pixels<'a> {
    pub vertices: Bytes<'a>,
    pub params: Bytes<'a>,
    pub packed: [Bytes<'a>; 2],
    pub sources: &'a [Sample; 2],
}

impl Plan {
    pub fn param_bytes(&self) -> usize {
        self.param_bytes as usize
    }

    // Each call to the original byte mixer has its own tail and zero rule.
    // Preserve call boundaries, including a separate call for each CPU row.
    pub fn picture(
        &self,
        initial: u64,
        record: &Record,
        raster: &Raster,
        data: Pixels<'_>,
        mut mix_mapped: impl FnMut(u64, Bytes<'_>) -> u64,
    ) -> u64 {
        if self.tiled || initial == 0 {
            return 0;
        }
        let [x0, y0, x1, y1] = record.scissor.map(u64::from);
        let header = [
            self.picture_key,
            u64::from(record.disabled),
            x0 << 32 | y0,
            x1 << 32 | y1,
            u64::from(record.count),
            raster.custom as u64,
        ];
        let mut hash = picture::mix_words(initial, header);
        if record.custom {
            hash = picture::mix_fields(hash, &raster.factors.map(|factor| factor as u32));
        }
        for (s, packed) in data.sources.iter().zip(data.packed) {
            let staged = s.handle == 0;
            if staged && packed.is_empty() {
                continue;
            }
            let two_planes = matches!(s.format, XR10_2P | compositor::YCC_2P | compositor::X420);
            if !picture::source(s.cached, staged, two_planes, s.generation != 0 && s.clean) {
                return 0;
            }
            if staged {
                let width = s.width as usize * compositor::bytes_per_pixel(s.format) as usize;
                for row in packed.chunks_exact(s.pitch as usize) {
                    hash = mix_mapped(hash, &row[..width]);
                }
            } else {
                let source = [
                    u64::from(s.handle),
                    u64::from(s.va),
                    u64::from(s.offset),
                    s.generation,
                ];
                hash = picture::mix_words(hash, source);
            }
        }
        hash = mix_mapped(hash, data.vertices);
        mix_mapped(hash, data.params)
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Action>() == 4 && align_of::<Action>() == 4);
    assert!(size_of::<Inputs>() == 56 && align_of::<Inputs>() == 4);
    assert!(offset_of!(Inputs, stages) == 0);
    assert!(offset_of!(Inputs, hits) == 40);
    assert!(offset_of!(Inputs, big_miss) == 42);
    assert!(offset_of!(Inputs, reservation) == 44);
    assert!(size_of::<Plan>() == 32 && align_of::<Plan>() == 8);
    assert!(offset_of!(Plan, picture_key) == 0);
    assert!(offset_of!(Plan, pipeline_key) == 8);
    assert!(offset_of!(Plan, vertex_bytes) == 16);
    assert!(offset_of!(Plan, param_bytes) == 20);
    assert!(offset_of!(Plan, tiled) == 24);
    assert!(offset_of!(Plan, opaque) == 25);
    assert!(size_of::<Room>() == 56 && align_of::<Room>() == 8);
    assert!(offset_of!(Room, usage) == 0);
    assert!(offset_of!(Room, streams) == 16);
    assert!(offset_of!(Room, count) == 40);
    assert!(offset_of!(Room, foreign) == 44);
    assert!(offset_of!(Room, active) == 48);
    assert!(offset_of!(Room, second_store) == 49);
    assert!(offset_of!(Room, copy) == 50);
    assert!(offset_of!(Room, cache_used) == 51);
    assert!(offset_of!(Room, commands_fit) == 52);
    assert!(size_of::<Bindings>() == 96 && align_of::<Bindings>() == 8);
    assert!(offset_of!(Bindings, pipeline) == 0);
    assert!(offset_of!(Bindings, vertex) == 8);
    assert!(offset_of!(Bindings, params) == 16);
    assert!(offset_of!(Bindings, textures) == 24);
    assert!(offset_of!(Bindings, tiled) == 40);
    assert!(offset_of!(Bindings, vertex_offset) == 48);
    assert!(offset_of!(Bindings, param_offset) == 52);
    assert!(offset_of!(Bindings, texture_offsets) == 56);
    assert!(offset_of!(Bindings, count) == 64);
    assert!(offset_of!(Bindings, width) == 68);
    assert!(offset_of!(Bindings, height) == 72);
    assert!(offset_of!(Bindings, clip) == 76);
    assert!(size_of::<Progress>() == 16 && align_of::<Progress>() == 4);
    assert!(offset_of!(Progress, vertex_bytes) == 0);
    assert!(offset_of!(Progress, param_bytes) == 4);
    assert!(offset_of!(Progress, draws) == 8);
    assert!(offset_of!(Progress, ops) == 12);
    assert!(size_of::<Sample>() == 40 && align_of::<Sample>() == 8);
    assert!(offset_of!(Sample, generation) == 0);
    assert!(offset_of!(Sample, handle) == 8);
    assert!(offset_of!(Sample, va) == 12);
    assert!(offset_of!(Sample, offset) == 16);
    assert!(offset_of!(Sample, pitch) == 20);
    assert!(offset_of!(Sample, width) == 24);
    assert!(offset_of!(Sample, height) == 28);
    assert!(offset_of!(Sample, format) == 32);
    assert!(offset_of!(Sample, clean) == 36);
    assert!(offset_of!(Sample, cached) == 37);
    assert!(size_of::<Record>() == 1008 && align_of::<Record>() == 8);
    assert!(offset_of!(Record, pipeline) == 0);
    assert!(offset_of!(Record, vertex) == 8);
    assert!(offset_of!(Record, vertex_offset) == 16);
    assert!(offset_of!(Record, stride) == 20);
    assert!(offset_of!(Record, attributes) == 24);
    assert!(offset_of!(Record, first) == 88);
    assert!(offset_of!(Record, count) == 92);
    assert!(offset_of!(Record, uniforms) == 96);
    assert!(offset_of!(Record, offsets) == 160);
    assert!(offset_of!(Record, tiled) == 192);
    assert!(offset_of!(Record, linear) == 200);
    assert!(offset_of!(Record, clamp) == 201);
    assert!(offset_of!(Record, unused_samplers) == 202);
    assert!(offset_of!(Record, texture_count) == 960);
    assert!(offset_of!(Record, viewport) == 964);
    assert!(offset_of!(Record, has_scissor) == 980);
    assert!(offset_of!(Record, scissor) == 984);
    assert!(offset_of!(Record, custom) == 1000);
    assert!(offset_of!(Record, factors) == 1001);
    assert!(offset_of!(Record, disabled) == 1007);
};
