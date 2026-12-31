//! Image storage in -[PectinV3DDevice rvNewTexture:heap:] at 78de17a.
//! The descriptor checks bound width and height to 7680, depth and array length
//! to 2048, and each block to 16 bytes. Even a cube array fits in 64-bit NSUInteger.
#![forbid(unsafe_code)]

use core::num::NonZeroUsize;
use pectin_graphics_layout::{stencil_pitch, stencil_size};

pub(crate) mod choice;
pub(crate) mod iosurface;

pub(crate) const MAX_LEVELS: usize = 15;

pub(crate) fn level_images(images: usize, volume: bool, level: usize) -> usize {
    if volume {
        // Both blits and attachments check depth before checking the mip level.
        // Past the final possible mip even the largest volume has one plane.
        (images >> level.min(MAX_LEVELS)).max(1)
    } else {
        images
    }
}

#[repr(C)]
pub(crate) struct Block {
    pub width: NonZeroUsize,
    pub height: NonZeroUsize,
    pub bytes: usize,
    pub format: usize,
}

#[repr(C)]
pub(crate) struct Image {
    pub pitch: usize,
    pub bytes: usize,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct MipChain {
    pub levels: usize,
    pub bytes: usize,
    pub offsets: [usize; MAX_LEVELS],
    pub pitches: [usize; MAX_LEVELS],
}

impl Block {
    pub(crate) fn image(&self, width: usize, height: usize, multisample: bool) -> Image {
        // A 4× sample grid doubles both dimensions. Raster rows align to 64 bytes.
        let scale = if multisample { 2 } else { 1 };
        const STENCIL8: usize = 253;
        const DEPTH32_STENCIL8: usize = 260;
        let pitch = if matches!(self.format, STENCIL8 | DEPTH32_STENCIL8) {
            // Match the native uint32_t dimensions passed to mfrp_{zs,s8}_pitch.
            stencil_pitch(
                width.wrapping_mul(scale) as u32,
                height.wrapping_mul(scale) as u32,
                self.format == DEPTH32_STENCIL8,
                stencil_size,
            ) as usize
        } else {
            let columns = width.div_ceil(self.width.get());
            columns
                .wrapping_mul(scale)
                .wrapping_mul(self.bytes)
                .wrapping_add(63)
                & !63
        };
        let rows = height.div_ceil(self.height.get());
        Image {
            pitch,
            bytes: pitch.wrapping_mul(rows).wrapping_mul(scale),
        }
    }

    pub(crate) fn mip_chain(
        &self,
        base: Image,
        width: usize,
        height: usize,
        depth: usize,
        images: usize,
        requested: usize,
    ) -> MipChain {
        let longest = width.max(height).max(depth).max(1);
        let full = longest.ilog2() as usize + 1;
        let mut chain = MipChain {
            levels: requested.clamp(1, full.min(MAX_LEVELS)),
            ..MipChain::default()
        };
        let mut image = base;
        for level in 0..chain.levels {
            if level != 0 {
                image = self.image((width >> level).max(1), (height >> level).max(1), false);
            }
            // Each level contains the same array slices or cube faces. Only a 3D
            // texture has depth > 1, and its number of planes shrinks at each mip.
            let planes = (depth >> level).max(1);
            chain.offsets[level] = chain.bytes;
            chain.pitches[level] = image.pitch;
            chain.bytes = chain
                .bytes
                .wrapping_add(image.bytes.wrapping_mul(images).wrapping_mul(planes));
        }
        chain
    }
}

pub(crate) struct Allocation {
    pub width: usize,
    pub height: usize,
    pub format: usize,
    pub bytes: usize,
    pub images: usize,
    pub levels: usize,
}

impl Allocation {
    pub(crate) fn prefers_gpu(&self, window_server: bool, target: bool) -> bool {
        const MIB: usize = 1024 * 1024;
        if self.images > 1 && self.bytes <= 64 * MIB {
            return true;
        }
        if !window_server {
            return false;
        }
        if (self.levels > 1 || target) && self.bytes <= 40 * MIB {
            return true;
        }
        let (minimum_side, limit) = match self.format {
            70 | 71 | 80 | 81 | 115 | 554 | 555 => (64, 40 * MIB),
            63 => (8, 16 * MIB),
            1 | 10 | 11 => (8, 4 * MIB),
            _ => return false,
        };
        self.width >= minimum_side && self.height >= minimum_side && self.bytes <= limit
    }
}
