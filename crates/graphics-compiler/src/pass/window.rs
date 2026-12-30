//! WindowServer AIR draws from graphics/metal/device.m at e741a8c.
#![forbid(unsafe_code)]

use super::{TEX_2D, Texture};
use crate::compiler::BUFFERS;
use crate::pass_ffi::Buffer;
use crate::texture::{self, SLOTS, Sampler};
use core::ffi::CStr;
use core::mem::offset_of;
use pectin_graphics_compositor::compiler::SurfaceRef;

// WindowServer clears the whole stage before installing the active
// bindings. The locked draw interface permits partially initialized slots.
#[repr(C)]
pub(crate) struct Stage {
    buffers: [Buffer; BUFFERS],
    textures: [Texture; SLOTS],
    samplers: [Sampler; SLOTS],
}

#[repr(C)]
pub(crate) struct Draw {
    mirrors: u32,
    draws: u32,
    window_server: bool,
    sampler_valid: bool,
    needs_shader: bool,
    dynamic_shader: bool,
    different_target: bool,
}

#[repr(C)]
pub(crate) struct Plan {
    mask: u32,
    wait_for_shader: bool,
    settle: bool,
    end_pass: bool,
}

#[repr(C)]
pub(crate) struct Sharing {
    window_server: bool,
    view: bool,
    parent: bool,
    settle: bool,
    cleared: bool,
    active: bool,
    shared: bool,
}

const _: () = {
    assert!(SLOTS == 16 && BUFFERS == 31);
    assert!(size_of::<Stage>() == 4752 && align_of::<Stage>() == 8);
    assert!(offset_of!(Stage, buffers) == 0 && offset_of!(Stage, textures) == 1488);
    assert!(offset_of!(Stage, samplers) == 4432);
    assert!(size_of::<Draw>() == 16 && align_of::<Draw>() == 4);
    assert!(offset_of!(Draw, mirrors) == 0 && offset_of!(Draw, draws) == 4);
    assert!(offset_of!(Draw, window_server) == 8 && offset_of!(Draw, sampler_valid) == 9);
    assert!(offset_of!(Draw, needs_shader) == 10 && offset_of!(Draw, dynamic_shader) == 11);
    assert!(offset_of!(Draw, different_target) == 12);
    assert!(size_of::<Plan>() == 8 && align_of::<Plan>() == 4);
    assert!(offset_of!(Plan, mask) == 0 && offset_of!(Plan, wait_for_shader) == 4);
    assert!(offset_of!(Plan, settle) == 5 && offset_of!(Plan, end_pass) == 6);
    assert!(size_of::<Sharing>() == 7 && align_of::<Sharing>() == 1);
    assert!(offset_of!(Sharing, window_server) == 0 && offset_of!(Sharing, view) == 1);
    assert!(offset_of!(Sharing, parent) == 2 && offset_of!(Sharing, settle) == 3);
    assert!(offset_of!(Sharing, cleared) == 4 && offset_of!(Sharing, active) == 5);
    assert!(offset_of!(Sharing, shared) == 6);
};

impl Texture {
    pub(crate) fn surface_ref(&self) -> SurfaceRef {
        SurfaceRef {
            handle: self.handle,
            surface_id: self.surface_id,
        }
    }

    fn dirty_surface(&self) -> bool {
        self.surface_id != 0 && self.gpu_clean == 0
    }

    fn full_size(&self) -> bool {
        self.width >= 1920 && self.height >= 1080
    }

    fn rgba16_full_hd(&self) -> bool {
        self.width == 1920 && self.height == 1080 && self.pixel_format == 115
    }

    fn raster_source(&self) -> bool {
        self.handle != 0 && self.kind == TEX_2D && self.levels <= 1
    }
}

impl Buffer {
    fn surface_ref(&self) -> SurfaceRef {
        SurfaceRef {
            handle: self.handle,
            surface_id: self.surface_id,
        }
    }
}

impl Draw {
    pub(crate) fn plan(
        self,
        target: &Texture,
        vertex: &Stage,
        fragment: &Stage,
        vertex_name: &[u8],
        fragment_name: &[u8],
        off: impl Fn(&'static CStr) -> bool,
    ) -> Plan {
        let mut mask = 0;
        // QuartzCore binds the backdrop as air.location_index 3.
        if fragment_name == b"downsample_8_frag_lph"
            && target.width <= 64
            && target.height <= 64
            && fragment.textures[3].full_size()
            && !off(c"ds8raw")
        {
            mask = 1 << 3;
        }
        // SkyLight's pixel-coordinate copy can read raster texels directly.
        let source = &fragment.textures[0];
        if self.window_server
            && source.raster_source()
            && source.rgba16_full_hd()
            && source.layers <= 1
            && texture::normalize(source.swizzle) == 0
            && target.rgba16_full_hd()
            && self.sampler_valid
            && fragment.samplers[0].pixel_copy()
            && vertex_name == b"SimpleVertex"
            && fragment_name == b"SimpleTextureFragment"
            && !off(c"skyraw")
        {
            mask |= 1;
        }
        if self.window_server && off(c"bigtmu") {
            for (slot, texture) in fragment.textures.iter().enumerate() {
                if texture.raster_source() && texture.pixel_format == 115 && texture.full_size() {
                    mask |= 1 << slot;
                }
            }
        }
        let settle = self.mirrors != 0
            || target.dirty_surface()
            || vertex
                .textures
                .iter()
                .zip(&fragment.textures)
                .any(|(v, f)| {
                    (v.handle != 0 && v.dirty_surface()) || (f.handle != 0 && f.dirty_surface())
                });
        Plan {
            mask,
            wait_for_shader: self.needs_shader || self.dynamic_shader,
            settle,
            end_pass: self.different_target || self.draws >= 256,
        }
    }
}

impl Sharing {
    pub(crate) fn eligible(
        self,
        target: &Texture,
        stages: [&Stage; 2],
        off: impl FnOnce() -> bool,
    ) -> bool {
        if self.settle
            || self.cleared
            || (self.active && !self.shared)
            || !self.window_server
            || self.view
            || self.parent
            || target.gpu_clean == 0
            || target.no_post_sync == 0
            || off()
        {
            return false;
        }
        let dst = target.surface_ref();
        // The WindowServer encoder binds only the first sixteen buffer
        // slots here. A buffer's surface ID alone can establish an alias.
        for stage in stages {
            if stage
                .textures
                .iter()
                .any(|t| t.handle != 0 && dst.aliases(t.surface_ref()))
                || stage.buffers[..16]
                    .iter()
                    .any(|b| dst.aliases(b.surface_ref()))
            {
                return false;
            }
        }
        true
    }
}

pub(crate) const MAX_READS: usize = 2 * (SLOTS + BUFFERS);

pub(crate) fn reads<'a>(
    stages: [&Stage; 2],
    output: &'a mut [SurfaceRef; MAX_READS],
) -> &'a [SurfaceRef] {
    // Submission inspects all 31 buffers. Keep repeated references in
    // vertex then fragment order, textures before buffers in each stage.
    let mut count = 0;
    for stage in stages {
        let textures = stage.textures.iter().map(Texture::surface_ref);
        let buffers = stage.buffers.iter().map(Buffer::surface_ref);
        for reference in textures.chain(buffers).filter(|r| r.handle != 0) {
            output[count] = reference;
            count += 1;
        }
    }
    &output[..count]
}
