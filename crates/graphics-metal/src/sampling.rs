//! Texture selection in graphics/metal/device.m and graphics/compositor/mfws_glue.inc at 326e738.
#![forbid(unsafe_code)]

use crate::math_ffi::{affine, finite, log2f};
use crate::texture::MAX_LEVELS;
use core::mem::MaybeUninit;
pub(crate) use pectin_graphics_layout::binding::Texture as Binding;

#[repr(C)]
pub(crate) struct Storage<'a> {
    pub base: *const u8,
    pub pitch: usize,
    pub width: usize,
    pub height: usize,
    pub levels: usize,
    pub offsets: &'a [usize; MAX_LEVELS],
    pub pitches: &'a [usize; MAX_LEVELS],
}

#[repr(C)]
pub(crate) struct Level {
    pub offset: usize,
    pub pitch: usize,
    pub width: usize,
    pub height: usize,
}

impl Storage<'_> {
    pub(crate) fn level(&self, index: usize) -> Option<Level> {
        if self.base.is_null() {
            return None;
        }
        if index == 0 {
            // IOSurface and buffer textures can have no mip table.
            return Some(Level {
                offset: 0,
                pitch: self.pitch,
                width: self.width,
                height: self.height,
            });
        }
        if index >= self.levels || index >= MAX_LEVELS {
            return None;
        }
        Some(Level {
            offset: self.offsets[index],
            pitch: self.pitches[index],
            width: (self.width >> index).max(1),
            height: (self.height >> index).max(1),
        })
    }

    // AIR bindings describe the BO directly, even without a CPU mapping.
    fn bind(&self, image: &mut Binding) {
        image.levels = self.levels as u32;
        image.level_offset[0] = image.offset;
        image.level_pitch[0] = image.pitch;
        for index in 1..self.levels.min(MAX_LEVELS) {
            image.level_offset[index] = image.offset.wrapping_add(self.offsets[index] as u32);
            image.level_pitch[index] = self.pitches[index] as u32;
        }
    }

    pub(crate) fn surface(&self, base: u32, index: usize, mix: f32) -> SurfaceLevels {
        let Some(level) = self.level(index) else {
            return SurfaceLevels::default();
        };
        let mut result = SurfaceLevels {
            valid: true,
            offset: base.wrapping_add(level.offset as u32),
            width: level.width as u32,
            height: level.height as u32,
            pitch: level.pitch as u32,
            ..SurfaceLevels::default()
        };
        if mix > 0.0
            && let Some(next) = self.level(index + 1)
        {
            result.next_offset = next.offset.wrapping_sub(level.offset) as u32;
            result.next_width = next.width as u32;
            result.next_height = next.height as u32;
            result.next_pitch = next.pitch as u32;
            result.mix = mix;
        }
        result
    }
}

fn image_count(kind: u8, depth: usize, images: usize) -> usize {
    // At level zero only 3D textures use their depth as the image count.
    if kind == 4 { depth } else { images }.max(1)
}

#[repr(C)]
pub(crate) struct MirrorSource {
    pub pitch: usize,
    pub height: usize,
    pub capacity: usize,
    pub depth: usize,
    pub images: usize,
    pub kind: u8,
    pub block_height: u8,
    pub contents: bool,
    pub imported: bool,
    pub parent: bool,
    pub backed: bool,
    pub connected: bool,
    pub allocated: bool,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct MirrorPlan {
    pub bytes: usize,
    pub host: bool,
    pub allocate: bool,
}

impl MirrorSource {
    pub(crate) fn plan(&self, upload: bool) -> MirrorPlan {
        // WindowServer can reuse a current mirror before flushing. Only
        // uploads need the device connection and a single image that fits.
        let mut plan = MirrorPlan {
            host: self.contents && !self.imported && !self.parent && !self.backed,
            ..MirrorPlan::default()
        };
        if !upload
            || !plan.host
            || !self.connected
            || image_count(self.kind, self.depth, self.images) > 1
            || self.block_height == 0
        {
            return plan;
        }
        let rows = self.height.div_ceil(usize::from(self.block_height));
        let bytes = self.pitch.wrapping_mul(rows);
        if bytes != 0 && bytes <= self.capacity {
            plan.bytes = bytes;
            plan.allocate = !self.allocated;
        }
        plan
    }
}

#[repr(C)]
pub(crate) struct Mirror {
    pub handle: u32,
    pub va: u32,
    pub generation: u64,
}

impl Mirror {
    pub(crate) fn bind(self, image: &mut Binding, current: Option<&u64>) -> bool {
        // An upload supplies only the mapping. Sampling additionally needs
        // the generation check, even immediately after a successful upload.
        if current.is_some_and(|&generation| self.handle == 0 || self.generation != generation) {
            return false;
        }
        image.handle = self.handle;
        image.va = self.va;
        image.offset = 0;
        if current.is_some() {
            image.generation = self.generation;
            image.no_post_sync = 1;
            image.owned_bo = 1;
            image.gpu_clean = 1;
        }
        true
    }
}

fn render_chain(levels: usize, parent: bool, imported: bool, handle: u32) -> bool {
    levels > 1 && !parent && !imported && handle != 0
}

pub(crate) fn color_chain(
    levels: usize,
    kind: u8,
    parent: bool,
    imported: bool,
    handle: u32,
) -> bool {
    // Only an owned 2D root has a complete store history across passes.
    kind == 0 && render_chain(levels, parent, imported, handle)
}

#[repr(C)]
pub(crate) struct AttachmentSlice<'a> {
    pub storage: Storage<'a>,
    pub level: usize,
    pub index: usize,
}

impl AttachmentSlice<'_> {
    fn bind(&self, image: &mut Binding) -> bool {
        // Level zero uses the mapped binding even without a CPU address.
        // Higher mips come from the original, possibly compressed texture.
        if self.level != 0 {
            let Some(level) = self.storage.level(self.level) else {
                return false;
            };
            image.offset = image.offset.wrapping_add(level.offset as u32);
            image.width = level.width as u32;
            image.height = level.height as u32;
            image.pitch = level.pitch as u32;
        }
        let stride = image.pitch.wrapping_mul(image.height);
        image.offset = image
            .offset
            .wrapping_add(stride.wrapping_mul(self.index as u32));
        true
    }
}

#[repr(C)]
pub(crate) struct View<'a> {
    pub storage: Storage<'a>,
    pub parent_offset: usize,
    pub pixel: usize,
    pub depth: usize,
    pub images: usize,
    pub alpha_pitch: usize,
    pub alpha: *const u8,
    pub generation: u64,
    pub root_handle: u32,
    pub swizzle: u32,
    pub surface_id: u32,
    pub kind: u8,
    pub parent: bool,
    pub imported: bool,
    pub root_owned: bool,
    pub root_buffer: bool,
    pub root_imported: bool,
    pub clean: bool,
    pub window_server: bool,
    pub compute: bool,
    pub mirrored: bool,
    pub shader: bool,
    pub shader_allocated: bool,
    pub shader_format: usize,
    pub attachment: Option<&'a AttachmentSlice<'a>>,
}

impl View<'_> {
    // Compute may bind a host mirror and requires the second plane of x420.
    // Render keeps the original attachment layout for depth/stencil setup.
    pub(crate) fn bind(&self, image: &mut Binding) -> bool {
        let handle = image.handle;
        if image.va == 0 {
            image.handle = 0;
        }
        if self.parent {
            image.offset = image.offset.wrapping_add(self.parent_offset as u32);
        }
        image.width = self.storage.width as u32;
        image.height = self.storage.height as u32;
        image.pitch = self.storage.pitch as u32;
        image.pixel_format = self.pixel as u32;
        image.surface_id = self.surface_id;
        image.swizzle = self.swizzle;
        image.kind = self.kind;
        image.layers = image_count(self.kind, self.depth, self.images) as u32;
        if !self.mirrored && !self.parent {
            image.generation = self.generation;
            image.owned_bo = u8::from(
                self.root_owned
                    && self.root_handle != 0
                    && self.root_handle == handle
                    && !self.root_imported
                    && !self.root_buffer,
            );
            image.gpu_clean = u8::from(self.clean);
            image.no_post_sync = u8::from(self.window_server);
        }
        // The render path checks the texture's BO before masking a missing
        // GPU address. Compute includes imported and buffer-backed chains.
        let chain = if self.compute {
            self.storage.levels > 1
        } else {
            render_chain(self.storage.levels, self.parent, self.imported, handle)
        };
        if !self.mirrored && chain {
            self.storage.bind(image);
        }
        if self.compute && self.pixel == 543 {
            if self.alpha.is_null() {
                return false;
            }
            let delta = self.alpha.addr().wrapping_sub(self.storage.base.addr());
            image.levels = 2;
            image.level_offset[1] = image.offset.wrapping_add(delta as u32);
            image.level_pitch[1] = self.alpha_pitch as u32;
        }
        if let Some(attachment) = self.attachment {
            return attachment.bind(image);
        }
        // Attachment setup needs the full pitch. Shader reads select a
        // plane using the original texture's root, even for decoded views.
        if self.shader && (self.compute || image.handle != 0) {
            match (image.pixel_format, self.shader_format) {
                (260, 260) => image.bind_depth(),
                (261, 260) => image.bind_stencil(true),
                (_, 253) if self.shader_allocated => image.bind_stencil(false),
                (253, _) => image.pixel_format = 13, // Stencil in linear rows.
                _ => {}
            }
        }
        true
    }
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct SurfaceLevels {
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub next_offset: u32,
    pub next_width: u32,
    pub next_height: u32,
    pub next_pitch: u32,
    pub mix: f32,
    pub valid: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Filter {
    pub normalized: i32,
    pub linear: i32,
    pub min_linear: u8,
    pub mag_linear: u8,
    pub mip: u8,
    pub valid: bool,
    pub min_lod: f32,
    pub max_lod: f32,
}

#[repr(C)]
pub(crate) struct Source<'a> {
    pub storage: Storage<'a>,
    pub bytes: usize,
    pub pixel: usize,
    pub bpp: usize,
    pub alpha: *const u8,
    pub alpha_pitch: usize,
    pub alpha_len: usize,
    pub filter: Filter,
}

// _rvDraw: in graphics/metal/device.m at d62631b. Dirty checks happen
// before resolving bindings. Optional masks and glass need separate rules.
#[repr(C)]
pub(crate) struct Sampling {
    pub bind: [bool; 2],
    pub required: [bool; 2],
    pub filtered: bool,
    pub alpha_only: bool,
    pub linear: bool,
}

#[repr(C)]
pub(crate) struct Samples {
    pub has: [bool; 2],
    pub missing: bool,
}

impl Sampling {
    pub(crate) fn sample<'a>(
        self,
        inputs: [Option<&Source<'_>>; 2],
        mut outputs: [&mut Texture; 2],
        maximum: f32,
        triangles: impl Iterator<Item = [&'a Vertex; 3]> + Clone,
    ) -> Samples {
        let mut has = [false; 2];
        for (slot, output) in outputs.iter_mut().enumerate() {
            let Some(source) = inputs[slot] else {
                continue;
            };
            if !output.initialize(source) {
                continue;
            }
            has[slot] = true;
            if !self.filtered {
                output.normalized = 1;
            } else if output.normalized < 0 {
                output.normalized = i32::from(slot == 1 || maximum <= 1.5);
            }
            if self.linear {
                output.linear = 1;
            }
            output.alpha_only = i32::from(slot == 0 && self.alpha_only);
        }
        let missing = (self.required[0] && !has[0]) || (self.required[1] && !has[1]);
        if self.filtered && !missing {
            for (slot, output) in outputs.into_iter().enumerate() {
                if has[slot]
                    && let Some(source) = inputs[slot]
                {
                    output.filter(source, triangles.clone(), slot == 1);
                }
            }
        }
        Samples { has, missing }
    }
}

#[repr(C)]
pub(crate) struct Texture {
    pub base: *const u8,
    pub pitch: usize,
    pub len: usize,
    pub width: i32,
    pub height: i32,
    pub pixel: usize,
    pub alpha: *const u8,
    pub alpha_pitch: usize,
    pub alpha_len: usize,
    pub normalized: i32,
    pub linear: i32,
    pub level: i32,
    pub mix: f32,
    pub alpha_only: i32,
}

impl Texture {
    fn initialize(&mut self, source: &Source<'_>) -> bool {
        let storage = &source.storage;
        if storage.base.is_null()
            || storage.width == 0
            || storage.height == 0
            || storage.pitch == 0
            || source.bytes == 0
            || !matches!(source.bpp, 1 | 2 | 4 | 8)
        {
            return false;
        }
        self.base = storage.base;
        self.pitch = storage.pitch;
        self.len = source.bytes;
        self.width = storage.width as i32;
        self.height = storage.height as i32;
        self.pixel = source.pixel;
        self.alpha = source.alpha;
        self.alpha_pitch = source.alpha_pitch;
        self.alpha_len = source.alpha_len;
        let filter = source.filter;
        self.normalized = if filter.valid { filter.normalized } else { -1 };
        self.linear = filter.linear;
        true
    }

    fn filter<'a>(
        &mut self,
        source: &Source<'_>,
        triangles: impl Iterator<Item = [&'a Vertex; 3]>,
        second: bool,
    ) {
        let storage = &source.storage;
        let filter = source.filter;
        if !filter.valid {
            return;
        }
        let mips =
            filter.mip != 0 && storage.levels > 1 && self.normalized != 0 && self.alpha.is_null();
        if !mips && filter.min_linear == filter.mag_linear {
            return;
        }
        let mut lod = self.lod(triangles, second);
        // Preserve both ordered comparisons for NaNs and reversed limits.
        if lod < filter.min_lod {
            lod = filter.min_lod;
        }
        if lod > filter.max_lod {
            lod = filter.max_lod;
        }
        self.linear = i32::from(if lod > 0.0 {
            filter.min_linear
        } else {
            filter.mag_linear
        });
        if !mips || lod <= 0.0 {
            return;
        }
        let last = (storage.levels - 1) as f32;
        if lod > last {
            lod = last;
        }
        let (index, mut mix) = if filter.mip == 1 {
            ((lod + 0.5) as i32, 0.0)
        } else {
            let index = lod as i32;
            (index, lod - index as f32)
        };
        if mix < 1.0 / 256.0 || self.linear == 0 {
            mix = 0.0;
        }
        let Some(level) = storage.level(index as usize) else {
            return;
        };
        self.base = storage.base.wrapping_add(level.offset);
        self.pitch = level.pitch;
        self.len = level.pitch.wrapping_mul(level.height);
        self.width = level.width as i32;
        self.height = level.height as i32;
        self.level = index;
        self.mix = mix;
    }

    // QuartzCore and SkyLight images have one scale. Measure the denser
    // screen axis of the first triangle with the greatest absolute area.
    fn lod<'a>(&self, triangles: impl Iterator<Item = [&'a Vertex; 3]>, second: bool) -> f32 {
        let [tw, th] = if self.normalized != 0 {
            [self.width as f32, self.height as f32]
        } else {
            [1.0, 1.0]
        };
        let slot = usize::from(second);
        let mut largest = 0.0;
        let mut density = 1.0;
        for [a, b, c] in triangles {
            let [x1, y1] = [b.x - a.x, b.y - a.y];
            let [x2, y2] = [c.x - a.x, c.y - a.y];
            let area = affine(-(x2 * y1), x1, y2);
            let size = area.abs();
            if size <= largest || size.is_nan() {
                continue;
            }
            let [u, v] = a.uv[slot];
            let [u1, v1] = [tw * (b.uv[slot][0] - u), th * (b.uv[slot][1] - v)];
            let [u2, v2] = [tw * (c.uv[slot][0] - u), th * (c.uv[slot][1] - v)];
            let ux = affine(-(u2 * y1), u1, y2) / area;
            let vx = affine(-(v2 * y1), v1, y2) / area;
            let uy = affine(-(u1 * x2), u2, x1) / area;
            let vy = affine(-(v1 * x2), v2, x1) / area;
            let dx = affine(vx * vx, ux, ux);
            let dy = affine(vy * vy, uy, uy);
            largest = size;
            density = if dx > dy { dx } else { dy };
        }
        if density > 0.0 && finite(density) {
            0.5 * log2f(density)
        } else {
            0.0
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Vertex {
    pub x: f32,
    pub y: f32,
    pub uv: [[f32; 2]; 2],
    pub color: [MaybeUninit<f32>; 4],
}
