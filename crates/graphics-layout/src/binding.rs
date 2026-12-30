//! Metal shader bindings from graphics-metal/src/sampling.rs and
//! graphics-compiler/src/pass.rs at 3b4a9627.
#![forbid(unsafe_code)]

use crate::image::MAX_LEVELS;
use core::mem::offset_of;

const DEPTH32: u32 = 252;
const STENCIL8: u32 = 253;
const DEPTH32_STENCIL8: u32 = 260;
const TEX_2D: u8 = 0;
const TEX_2D_MS: u8 = 6;

// The compiler's mfcs_texture. The native mapper supplies the selected
// handle, GPU address and offset within the underlying image.
#[repr(C)]
pub struct Texture {
    pub handle: u32,
    pub va: u32,
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub pixel_format: u32,
    pub swizzle: u32,
    pub kind: u8,
    pub layers: u32,
    pub levels: u32,
    pub level_offset: [u32; MAX_LEVELS],
    pub level_pitch: [u32; MAX_LEVELS],
    pub generation: u64,
    pub gpu_clean: u8,
    pub no_post_sync: u8,
    pub owned_bo: u8,
    pub surface_id: u32,
}

const _: () = {
    assert!(size_of::<Texture>() == 184 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, handle) == 0 && offset_of!(Texture, va) == 4);
    assert!(offset_of!(Texture, offset) == 8 && offset_of!(Texture, width) == 12);
    assert!(offset_of!(Texture, height) == 16 && offset_of!(Texture, pitch) == 20);
    assert!(offset_of!(Texture, pixel_format) == 24 && offset_of!(Texture, swizzle) == 28);
    assert!(offset_of!(Texture, kind) == 32 && offset_of!(Texture, layers) == 36);
    assert!(offset_of!(Texture, levels) == 40 && offset_of!(Texture, level_offset) == 44);
    assert!(offset_of!(Texture, level_pitch) == 104 && offset_of!(Texture, generation) == 168);
    assert!(offset_of!(Texture, gpu_clean) == 176 && offset_of!(Texture, no_post_sync) == 177);
    assert!(offset_of!(Texture, owned_bo) == 178 && offset_of!(Texture, surface_id) == 180);
};

impl Texture {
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
}
