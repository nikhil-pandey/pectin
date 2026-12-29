//! Render pass layout and the memory occupied by its attachment and texture views.
//! The caller retains every buffer and creates the V3D surfaces in pass order.
#![forbid(unsafe_code)]

pub(crate) mod bindings;
pub(crate) mod creation;
pub(crate) mod params;
pub(crate) mod targets;

use crate::texture::format::{self, Native};
use core::mem::offset_of;

const DEPTH16: u32 = 250;
const DEPTH32: u32 = 252;
const STENCIL8: u32 = 253;
const DEPTH32_STENCIL8: u32 = 260;
const MAX_LAYERS: u32 = 256;
const MAX_LEVELS: usize = 15;

// The native comparison supplies synthetic dimensions. Production queries
// the same V3D format and geometry code as the job encoder.
pub(crate) struct V3d;

impl Formats for V3d {
    fn cpp(&self, format: u32) -> u32 {
        pectin_graphics_layout::image::cpp(format)
    }

    fn resolvable(&self, format: u32) -> bool {
        pectin_graphics_layout::image::blends(format)
    }

    fn uif_size(&self, width: u32, height: u32, format: u32) -> u32 {
        pectin_graphics_layout::image::uif_size(width, height, format)
    }
}

#[repr(u8)]
#[derive(Default)]
pub enum Status {
    #[default]
    Ready,
    Unused,
    Samples,
    Layers,
    MultisampleArray,
    Xr,
    Unsupported,
    NoMemory,
    Alignment,
    LayerStride,
    MissingResolve,
    SingleSampleResolve,
    Unresolvable,
    ResolveAlignment,
    DepthStencilFormat,
    DepthStencilMemory,
}

#[repr(C)]
pub struct Pass {
    width: u32,
    height: u32,
    samples: u32,
    layers: u32,
    zs_format: u8,
    has_depth: bool,
    has_stencil: bool,
    zs_on: bool,
    status: Status,
}

impl Pass {
    pub fn new(
        width: u32,
        height: u32,
        samples: u32,
        layers: u32,
        depth: u32,
        stencil: u32,
    ) -> Self {
        let status = if samples > 1 && samples != 4 {
            Status::Samples
        } else if layers > MAX_LAYERS {
            Status::Layers
        } else if layers > 1 && samples == 4 {
            Status::MultisampleArray
        } else {
            Status::Ready
        };
        let zs_format = match depth {
            DEPTH16 => Native::D16,
            DEPTH32 | DEPTH32_STENCIL8 => Native::D32F,
            _ => Native::D24S8,
        };
        Self {
            width,
            height,
            samples: if samples == 4 { 4 } else { 1 },
            layers: layers.max(1),
            zs_format: zs_format as u8,
            has_depth: depth != 0 && depth != STENCIL8,
            has_stencil: stencil != 0,
            zs_on: depth != 0 || stencil != 0,
            status,
        }
    }
}

// The native mfrp_attachment is shared by color, resolve, depth and stencil.
#[repr(C)]
pub struct Attachment {
    pixel_format: u32,
    handle: u32,
    va: u32,
    offset: u32,
    width: u32,
    height: u32,
    pitch: u32,
    load: u8,
    store: u8,
    resolve_handle: u32,
    resolve_va: u32,
    resolve_offset: u32,
    resolve_pitch: u32,
    resolve: u8,
    resolve_gpu_clean: u8,
    resolve_no_post_sync: u8,
    clear: [f64; 4],
    gpu_clean: u8,
    no_post_sync: u8,
    layer_stride: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Target {
    pub(crate) bytes: u32,
    offset: u32,
    width: u32,
    height: u32,
    pitch: u32,
    layer_stride: u32,
    format: u8,
    load: u8,
    store: bool,
    status: Status,
}

impl Target {
    fn skipped(status: Status) -> Self {
        Self {
            status,
            ..Self::default()
        }
    }
}

// Return a NUL-terminated diagnostic only on the rejection path. The
// native adapter still applies the caller's snprintf truncation limit.
#[repr(C)]
pub struct Diagnostic {
    text: [u8; 192],
}

pub(crate) fn error(message: core::fmt::Arguments<'_>) -> Diagnostic {
    use std::io::Write;
    let mut text = [0; 192];
    let _ = (&mut text[..191]).write_fmt(message);
    Diagnostic { text }
}

impl Target {
    pub fn diagnostic(&self, a: &Attachment, index: u32) -> Diagnostic {
        use std::io::Write;
        let mut text = [0; 192];
        let mut dst = &mut text[..191];
        let aspect = if index == 0 { "depth" } else { "stencil" };
        let _ = match self.status {
            Status::Xr => write!(dst, "BGR10_XR requires single-sample colour 0"),
            Status::Unsupported => write!(
                dst,
                "colour attachment {index}: pixel format {} is not supported",
                a.pixel_format
            ),
            Status::NoMemory => write!(dst, "colour attachment {index} has no GPU memory"),
            Status::Alignment => write!(
                dst,
                "colour attachment {index} is misaligned for the tile buffer (offset {}, pitch {})",
                a.offset, a.pitch
            ),
            Status::LayerStride => write!(
                dst,
                "colour attachment {index}: slices {} bytes apart, misaligned for the tile buffer",
                a.layer_stride
            ),
            Status::MissingResolve => write!(
                dst,
                "colour attachment {index}: multisample resolve without a resolve texture"
            ),
            Status::SingleSampleResolve => write!(
                dst,
                "colour attachment {index}: a resolve texture for a single-sampled attachment"
            ),
            Status::Unresolvable => write!(
                dst,
                "colour attachment {index}: pixel format {} cannot be resolved (V3D's tile buffer averages 8-bit and 16-bit float formats only)",
                a.pixel_format
            ),
            Status::ResolveAlignment => write!(
                dst,
                "colour attachment {index}: resolve texture misaligned for the tile buffer (offset {}, pitch {})",
                a.resolve_offset, a.resolve_pitch
            ),
            Status::DepthStencilFormat => write!(
                dst,
                "{aspect} attachment format {} does not support load/store",
                a.pixel_format
            ),
            Status::DepthStencilMemory => {
                write!(dst, "{aspect} attachment has invalid GPU memory or layout")
            }
            Status::Ready
            | Status::Unused
            | Status::Samples
            | Status::Layers
            | Status::MultisampleArray => Ok(()),
        };
        Diagnostic { text }
    }
}

// Four samples occupy a 2 x 2 group in the stored image.
fn sample_scale(samples: u32) -> u32 {
    if samples == 4 { 2 } else { 1 }
}

impl Attachment {
    pub fn color(&self, pass: &Pass, index: u32, formats: &impl Formats) -> Target {
        if self.pixel_format == 0 {
            return Target::skipped(Status::Unused);
        }
        let Some(format) = format::target(self.pixel_format) else {
            return Target::skipped(Status::Unsupported);
        };
        if format == Native::Bgr10Xr as u8 && (index != 0 || pass.samples != 1) {
            return Target::skipped(Status::Xr);
        }
        if self.handle == 0 || self.va == 0 {
            return Target::skipped(Status::NoMemory);
        }
        let scale = sample_scale(pass.samples);
        let cpp = formats.cpp(format.into());
        // Preserve the unsigned 32-bit products used for color surfaces. The
        // separate depth/stencil path checks its end address in 64 bits.
        if !self.pitch.is_multiple_of(16)
            || !self.offset.is_multiple_of(16)
            || self.pitch < scale.wrapping_mul(self.width).wrapping_mul(cpp)
        {
            return Target::skipped(Status::Alignment);
        }
        let image = self.pitch.wrapping_mul(self.height);
        let layer_stride = if pass.layers > 1 {
            if !self.layer_stride.is_multiple_of(16) || self.layer_stride < image {
                return Target::skipped(Status::LayerStride);
            }
            self.layer_stride
        } else {
            0
        };
        Target {
            bytes: image
                .wrapping_mul(scale)
                .wrapping_add(pass.layers.wrapping_sub(1).wrapping_mul(layer_stride)),
            offset: self.offset,
            width: self.width,
            height: self.height,
            pitch: self.pitch,
            layer_stride,
            format,
            load: match self.load {
                1 | 2 => self.load,
                _ => 0,
            },
            store: self.store != 0,
            status: Status::Ready,
        }
    }

    // Resolve validation follows the allocation of the primary surface.
    // A supplied resolve texture remains available for a late store action.
    pub fn resolve(&self, pass: &Pass, format: u8, formats: &impl Formats) -> Target {
        if self.resolve_handle == 0 {
            return Target::skipped(if self.resolve != 0 {
                Status::MissingResolve
            } else {
                Status::Unused
            });
        }
        if pass.samples != 4 {
            return Target::skipped(Status::SingleSampleResolve);
        }
        if !formats.resolvable(format.into()) {
            return Target::skipped(Status::Unresolvable);
        }
        if self.resolve_va == 0
            || !self.resolve_pitch.is_multiple_of(16)
            || !self.resolve_offset.is_multiple_of(16)
            || self.resolve_pitch < self.width.wrapping_mul(formats.cpp(format.into()))
        {
            return Target::skipped(Status::ResolveAlignment);
        }
        Target {
            bytes: self.resolve_pitch.wrapping_mul(self.height),
            offset: self.resolve_offset,
            width: self.width,
            height: self.height,
            pitch: self.resolve_pitch,
            format,
            store: self.resolve != 0,
            ..Target::default()
        }
    }

    pub fn depth_stencil(&self, pass: &Pass, stencil: bool, formats: &impl Formats) -> Target {
        if self.pixel_format == 0 || (self.load != 1 && self.store == 0) {
            return Target::skipped(Status::Unused);
        }
        let format = match (stencil, self.pixel_format) {
            (true, STENCIL8 | DEPTH32_STENCIL8) => Native::S8,
            (false, DEPTH16) => Native::D16,
            (false, DEPTH32 | DEPTH32_STENCIL8) => Native::D32F,
            _ => return Target::skipped(Status::DepthStencilFormat),
        };
        let combined = self.pixel_format == DEPTH32_STENCIL8;
        let scale = sample_scale(pass.samples);
        let pitch = if combined { self.pitch / 2 } else { self.pitch };
        let image = (u64::from(self.pitch) * u64::from(self.height)).wrapping_mul(scale.into());
        let end = image
            .wrapping_add(self.offset.into())
            .wrapping_add(u64::from(pass.layers.wrapping_sub(1)) * u64::from(self.layer_stride));
        let width = self.width.wrapping_mul(scale);
        let height = self.height.wrapping_mul(scale);
        let storage = if combined { Native::D32F } else { format };
        if self.handle == 0
            || self.va == 0
            || self.width < pass.width
            || self.height < pass.height
            || !self.offset.is_multiple_of(16)
            || !pitch.is_multiple_of(16)
            || (combined && !self.pitch.is_multiple_of(128))
            || ((stencil || combined)
                && (!self.offset.is_multiple_of(64)
                    || !self.layer_stride.is_multiple_of(64)
                    || self.pitch < formats.stencil_pitch(width, height, combined)))
            || u64::from(pitch)
                < (u64::from(scale) * u64::from(self.width))
                    .wrapping_mul(u64::from(formats.cpp(storage as u32)))
            || end > u64::from(u32::MAX)
            || end > (1u64 << 32) - u64::from(self.va)
            || (pass.layers > 1
                && (!self.layer_stride.is_multiple_of(16) || u64::from(self.layer_stride) < image))
        {
            return Target::skipped(Status::DepthStencilMemory);
        }
        // Depth is raster and keeps pixel dimensions. Stencil is UIF and
        // starts after the D32F half of a combined image.
        Target {
            bytes: end as u32,
            offset: if stencil && combined {
                self.offset.wrapping_add((image / 2) as u32)
            } else {
                self.offset
            },
            width: if stencil { width } else { self.width },
            height: if stencil { height } else { self.height },
            pitch,
            layer_stride: self.layer_stride,
            format: format as u8,
            load: u8::from(self.load == 1),
            store: self.store != 0,
            status: Status::Ready,
        }
    }
}

pub(crate) trait Formats {
    fn cpp(&self, format: u32) -> u32;
    fn resolvable(&self, format: u32) -> bool;
    fn uif_size(&self, width: u32, height: u32, format: u32) -> u32;

    fn stencil_pitch(&self, width: u32, height: u32, combined: bool) -> u32 {
        pectin_graphics_layout::stencil_pitch(width, height, combined, |w, h| {
            self.uif_size(w, h, Native::S8 as u32)
        })
    }

    fn scratch(&self, width: u32, height: u32, samples: u32, layers: u32, format: u8) -> Target {
        let scale = sample_scale(samples);
        let width = width.wrapping_mul(scale);
        let height = height.wrapping_mul(scale);
        let image = self
            .uif_size(width, height, format.into())
            .wrapping_add(4095)
            & !4095;
        Target {
            bytes: image.checked_mul(layers).unwrap_or(0),
            width,
            height,
            layer_stride: if layers > 1 { image } else { 0 },
            format,
            ..Target::default()
        }
    }
}

const TEX_2D: u8 = 0;
const TEX_3D: u8 = 4;
pub(crate) const TEX_2D_MS: u8 = 6;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Texture {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    pub(crate) pixel_format: u32,
    pub(crate) swizzle: u32,
    pub(crate) kind: u8,
    pub(crate) layers: u32,
    pub(crate) levels: u32,
    pub(crate) level_offset: [u32; MAX_LEVELS],
    pub(crate) level_pitch: [u32; MAX_LEVELS],
    pub(crate) generation: u64,
    pub(crate) gpu_clean: u8,
    no_post_sync: u8,
    pub(crate) owned_bo: u8,
    pub(crate) surface_id: u32,
}

impl Texture {
    // rp_predict_key supplies a zeroed 2D binding. A single row also
    // passes the OpenCL 1D exception in Texture::key.
    pub(crate) fn predict(&mut self) {
        self.handle = 1;
        self.pixel_format = 115; // RGBA16Float represents the non-wide TMU class.
        self.width = 1;
        self.height = 1;
        self.pitch = 8;
    }

    pub fn bind_depth(&mut self) {
        // Each mip starts with D32F. Preserve its offset past all previous
        // planes. Arrays need a separate image stride to skip stencil.
        if self.pixel_format != DEPTH32_STENCIL8
            || self.owned_bo == 0
            || self.kind != TEX_2D
            || self.layers > 1
            || self.levels > MAX_LEVELS as u32
        {
            return;
        }
        self.pixel_format = DEPTH32;
        self.pitch /= 2;
        for pitch in &mut self.level_pitch[..self.levels as usize] {
            *pitch /= 2;
        }
    }

    pub fn bind_stencil(&mut self, combined: bool) {
        if !matches!(self.kind, TEX_2D | TEX_2D_MS) {
            self.handle = 0;
            return;
        }
        if combined {
            let scale = if self.kind == TEX_2D_MS { 2 } else { 1 };
            let image = self.pitch.wrapping_mul(self.height).wrapping_mul(scale);
            self.offset = self.offset.wrapping_add(image / 2);
        }
        self.pixel_format = STENCIL8;
        self.levels = 1;
    }

    pub(crate) fn source_span(&self) -> u32 {
        self.byte_span(crate::texture::format::block_height(self.pixel_format))
    }

    pub fn byte_span(&self, block_height: u32) -> u32 {
        let side = block_height.max(1);
        let rows = |height: u32| height.wrapping_add(side - 1) / side;
        let layers = self.layers.max(1);
        let scale = if self.kind == TEX_2D_MS { 2 } else { 1 };
        let mut span = self
            .pitch
            .wrapping_mul(rows(self.height))
            .wrapping_mul(layers)
            .wrapping_mul(scale);
        for level in 1..(self.levels as usize).min(MAX_LEVELS) {
            let height = (self.height >> level).max(1);
            let images = if self.kind == TEX_3D {
                (layers >> level).max(1)
            } else {
                layers
            };
            if let Some(offset) = self.level_offset[level].checked_sub(self.offset) {
                let bytes = self.level_pitch[level]
                    .wrapping_mul(rows(height))
                    .wrapping_mul(images);
                span = span.max(offset.wrapping_add(bytes));
            }
        }
        span
    }
}

const _: () = {
    assert!(size_of::<Diagnostic>() == 192 && align_of::<Diagnostic>() == 1);
    assert!(offset_of!(Diagnostic, text) == 0);
    assert!(size_of::<Pass>() == 24 && align_of::<Pass>() == 4);
    assert!(offset_of!(Pass, width) == 0);
    assert!(offset_of!(Pass, height) == 4);
    assert!(offset_of!(Pass, samples) == 8);
    assert!(offset_of!(Pass, layers) == 12);
    assert!(offset_of!(Pass, zs_format) == 16);
    assert!(offset_of!(Pass, has_depth) == 17);
    assert!(offset_of!(Pass, has_stencil) == 18);
    assert!(offset_of!(Pass, zs_on) == 19);
    assert!(offset_of!(Pass, status) == 20);
    assert!(size_of::<Target>() == 28 && align_of::<Target>() == 4);
    assert!(offset_of!(Target, bytes) == 0);
    assert!(offset_of!(Target, offset) == 4);
    assert!(offset_of!(Target, width) == 8);
    assert!(offset_of!(Target, height) == 12);
    assert!(offset_of!(Target, pitch) == 16);
    assert!(offset_of!(Target, layer_stride) == 20);
    assert!(offset_of!(Target, format) == 24);
    assert!(offset_of!(Target, load) == 25);
    assert!(offset_of!(Target, store) == 26);
    assert!(offset_of!(Target, status) == 27);
    assert!(size_of::<Attachment>() == 96 && align_of::<Attachment>() == 8);
    assert!(offset_of!(Attachment, pixel_format) == 0);
    assert!(offset_of!(Attachment, handle) == 4);
    assert!(offset_of!(Attachment, va) == 8);
    assert!(offset_of!(Attachment, offset) == 12);
    assert!(offset_of!(Attachment, width) == 16);
    assert!(offset_of!(Attachment, height) == 20);
    assert!(offset_of!(Attachment, pitch) == 24);
    assert!(offset_of!(Attachment, load) == 28);
    assert!(offset_of!(Attachment, store) == 29);
    assert!(offset_of!(Attachment, resolve_handle) == 32);
    assert!(offset_of!(Attachment, resolve_va) == 36);
    assert!(offset_of!(Attachment, resolve_offset) == 40);
    assert!(offset_of!(Attachment, resolve_pitch) == 44);
    assert!(offset_of!(Attachment, resolve) == 48);
    assert!(offset_of!(Attachment, resolve_gpu_clean) == 49);
    assert!(offset_of!(Attachment, resolve_no_post_sync) == 50);
    assert!(offset_of!(Attachment, clear) == 56);
    assert!(offset_of!(Attachment, gpu_clean) == 88);
    assert!(offset_of!(Attachment, no_post_sync) == 89);
    assert!(offset_of!(Attachment, layer_stride) == 92);
    assert!(size_of::<Texture>() == 184 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, handle) == 0);
    assert!(offset_of!(Texture, va) == 4);
    assert!(offset_of!(Texture, offset) == 8);
    assert!(offset_of!(Texture, width) == 12);
    assert!(offset_of!(Texture, height) == 16);
    assert!(offset_of!(Texture, pitch) == 20);
    assert!(offset_of!(Texture, pixel_format) == 24);
    assert!(offset_of!(Texture, swizzle) == 28);
    assert!(offset_of!(Texture, kind) == 32);
    assert!(offset_of!(Texture, layers) == 36);
    assert!(offset_of!(Texture, levels) == 40);
    assert!(offset_of!(Texture, level_offset) == 44);
    assert!(offset_of!(Texture, level_pitch) == 104);
    assert!(offset_of!(Texture, generation) == 168);
    assert!(offset_of!(Texture, gpu_clean) == 176);
    assert!(offset_of!(Texture, no_post_sync) == 177);
    assert!(offset_of!(Texture, owned_bo) == 178);
    assert!(offset_of!(Texture, surface_id) == 180);
};

// Metal exposes 32,768 eight-byte results. V3D groups its 32-bit counters
// in rows of 16 at 1 KiB intervals (Mesa v3dv_query.c).
pub const COUNTERS: usize = 1024;
pub(crate) const MAX_COUNTERS: usize = 32768;
pub const COUNTER_BYTES: usize = counter_offset(COUNTERS);

const fn counter_offset(index: usize) -> usize {
    index / 16 * 1024 + index % 16 * 4
}

#[repr(C)]
pub struct Counter {
    pub buffer: u32,
    pub offset: u32,
}

const _: () = {
    assert!(size_of::<Counter>() == 8 && align_of::<Counter>() == 4);
    assert!(offset_of!(Counter, buffer) == 0 && offset_of!(Counter, offset) == 4);
};

pub fn counter(offset: u32, size: usize) -> Option<Counter> {
    let offset = offset as usize;
    let slot = offset / 8;
    if !offset.is_multiple_of(8) || slot >= MAX_COUNTERS || offset + 8 > size {
        return None;
    }
    Some(Counter {
        buffer: (slot / COUNTERS) as u32,
        offset: counter_offset(slot % COUNTERS) as u32,
    })
}

// A successfully allocated counter publishes exactly one client result
// slot. The hardware counter layout is independent of the result mode.
#[repr(C)]
pub(crate) struct VisibilityTarget {
    pub(crate) counter: Counter,
    index: u32,
    mode: u8,
}

const _: () = {
    assert!(size_of::<VisibilityTarget>() == 16 && align_of::<VisibilityTarget>() == 4);
    assert!(offset_of!(VisibilityTarget, counter) == 0 && offset_of!(VisibilityTarget, index) == 8);
    assert!(offset_of!(VisibilityTarget, mode) == 12);
};

const BOOLEAN: u8 = 1;
const COUNTING: u8 = 2;

pub(crate) fn visibility_target(offset: u32, size: usize, boolean: bool) -> VisibilityTarget {
    let Some(counter) = counter(offset, size) else {
        return VisibilityTarget {
            counter: Counter {
                buffer: u32::MAX,
                offset: 0,
            },
            index: 0,
            mode: 0,
        };
    };
    VisibilityTarget {
        counter,
        index: offset / 8,
        mode: if boolean { BOOLEAN } else { COUNTING },
    }
}

pub fn visibility(
    modes: &[u8; COUNTERS],
    gpu: &[u8; COUNTER_BYTES],
    mut update: impl FnMut(usize, bool, u32),
) {
    for (index, &mode) in modes.iter().enumerate() {
        if mode != 0 {
            let at = counter_offset(index);
            let count = u32::from_ne_bytes([gpu[at], gpu[at + 1], gpu[at + 2], gpu[at + 3]]);
            update(index, mode == BOOLEAN, count);
        }
    }
}

pub fn accumulate(previous: u64, boolean: bool, count: u32) -> u64 {
    if boolean {
        previous | u64::from(count != 0)
    } else {
        previous.wrapping_add(u64::from(count))
    }
}

// Compute checks the uploaded mip chain and the access requested by the
// kernel. Render stages validate the base image and allow unbound zero reads.
#[repr(u8)]
#[derive(Default)]
pub(crate) enum BindingStatus {
    #[default]
    Ready,
    Unsupported,
    CompressedWrite,
    SubsampledWrite,
    Misaligned,
    MisalignedMip,
    WrongKind,
    InvalidSwizzle,
    UnboundTexture,
    UnboundSampler,
}

fn kind_name(kind: u8) -> &'static str {
    match kind {
        0 => "2D",
        1 => "1D",
        2 => "1D array",
        3 => "2D array",
        4 => "3D",
        5 => "cube",
        6 => "2D multisample",
        7 => "cube array",
        _ => "unknown",
    }
}

impl BindingStatus {
    pub(crate) fn diagnostic<'a>(
        self,
        slot: u8,
        expected: u8,
        level: u8,
        render: bool,
        bound: impl FnOnce() -> &'a Texture,
    ) -> Diagnostic {
        use BindingStatus::*;
        use std::io::Write;
        let mut text = [0; 192];
        let mut dst = &mut text[..191];
        let _ = match self {
            Ready => return Diagnostic { text },
            UnboundSampler => write!(dst, "sampler {slot} is not bound"),
            UnboundTexture => write!(dst, "texture {slot} is not bound or has no GPU memory"),
            CompressedWrite => write!(dst, "texture {slot} (compressed) cannot be written"),
            Unsupported => write!(
                dst,
                "texture {slot} pixel format {} is not supported",
                bound().pixel_format
            ),
            SubsampledWrite => write!(
                dst,
                "texture {slot} pixel format {} (4:2:x) cannot be written",
                bound().pixel_format
            ),
            Misaligned if render => write!(dst, "texture {slot} is misaligned"),
            Misaligned => {
                let t = bound();
                write!(
                    dst,
                    "texture {slot} is misaligned (offset {}, pitch {})",
                    t.offset, t.pitch
                )
            }
            MisalignedMip => {
                let t = bound();
                let i = usize::from(level);
                write!(
                    dst,
                    "texture {slot} mip {level} is misaligned (offset {}, pitch {})",
                    t.level_offset[i], t.level_pitch[i]
                )
            }
            WrongKind => {
                let consumer = if render { "function" } else { "kernel" };
                write!(
                    dst,
                    "texture {slot} is a {} texture, the {consumer} takes a {} texture",
                    kind_name(bound().kind),
                    kind_name(expected)
                )
            }
            InvalidSwizzle => write!(
                dst,
                "texture {slot} swizzle {:08x} is not a MTLTextureSwizzleChannels",
                bound().swizzle
            ),
        };
        Diagnostic { text }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct TextureKey {
    pub(crate) status: BindingStatus,
    pub(crate) level: u8,
    pub(crate) expected: u8,
    pub(crate) format: u8,
    pub(crate) swizzle: u32,
}

const _: () = {
    assert!(size_of::<TextureKey>() == 8 && align_of::<TextureKey>() == 4);
    assert!(offset_of!(TextureKey, status) == 0 && offset_of!(TextureKey, level) == 1);
    assert!(offset_of!(TextureKey, expected) == 2 && offset_of!(TextureKey, format) == 3);
    assert!(offset_of!(TextureKey, swizzle) == 4);
};

// MF_AIR_TEX_* argument dimensions to MFCS_TEX_* binding kinds.
fn expected_kind(dimension: u8) -> u8 {
    match dimension {
        1 => 1,       // 1D
        2 => 2,       // 1D array
        4 | 8 => 3,   // 2D array
        5 => 4,       // 3D
        3 | 9 => 5,   // cube
        10 | 11 => 6, // 2D multisample
        6 | 12 => 7,  // cube array
        _ => 0,       // 2D, including an unspecified dimension
    }
}

impl Texture {
    pub fn key(&self, dimension: u8, render: bool, read: bool, write: bool) -> TextureKey {
        let mut key = TextureKey::default();
        let accessed = render || read || write;
        if let Some(format) = format::lookup(self.pixel_format) {
            if write && format.tmu_only() {
                key.status = BindingStatus::CompressedWrite;
                return key;
            }
            if write && format.is_subsampled() {
                key.status = BindingStatus::SubsampledWrite;
                return key;
            }
            let aligned = |value: u32| value.is_multiple_of(u32::from(format.alignment));
            if !aligned(self.offset) || !aligned(self.pitch) {
                key.status = BindingStatus::Misaligned;
                return key;
            }
            if !render {
                for level in 1..(self.levels as usize).min(MAX_LEVELS) {
                    if self.level_offset[level] < self.offset
                        || !aligned(self.level_offset[level])
                        || !aligned(self.level_pitch[level])
                    {
                        key.level = level as u8;
                        key.status = BindingStatus::MisalignedMip;
                        return key;
                    }
                }
            }
            key.format = format.key;
        } else if accessed {
            key.status = BindingStatus::Unsupported;
            return key;
        }

        key.expected = expected_kind(dimension);
        // OpenCL represents one-dimensional images as one-row 2D textures.
        let one_row = self.height == 1 && matches!((key.expected, self.kind), (1, 0) | (2, 3));
        if self.kind != key.expected && !one_row {
            key.status = BindingStatus::WrongKind;
        } else if accessed {
            key.swizzle = crate::texture::normalize(self.swizzle);
            if key.swizzle == u32::MAX {
                key.status = BindingStatus::InvalidSwizzle;
            }
        }
        key
    }
}

// A scratch surface only carries depth or stencil between jobs. The
// encoder can discard it, but cannot request it as a final store.
pub(crate) fn aspect_store(store: bool, bound: bool, scratch: bool) -> bool {
    !store || (bound && !scratch)
}

pub(crate) fn color_store(index: u32, bound: bool, resolve: bool, destination: bool) -> Diagnostic {
    use std::io::Write;
    let mut text = [0; 192];
    let mut dst = &mut text[..191];
    if !bound {
        let _ = write!(
            dst,
            "store action for colour attachment {index}, which the pass does not have"
        );
    } else if resolve && !destination {
        let _ = write!(
            dst,
            "colour attachment {index}: multisample resolve without a resolve texture"
        );
    }
    Diagnostic { text }
}
