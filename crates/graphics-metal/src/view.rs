//! Texture views in -[PectinV3DTexture rvViewWithPixelFormat:…] at da19de3.
#![forbid(unsafe_code)]

use crate::descriptor::{
    CUBE, CUBE_ARRAY, D1, D1_ARRAY, D2, D2_ARRAY, D3, normalize_swizzle, supports_blocks,
};
use crate::texture::{MAX_LEVELS, MipChain};
use core::ffi::CStr;
use core::num::NonZeroU8;

#[repr(C)]
pub(crate) struct Parent {
    pub kind: usize,
    pub format: usize,
    pub levels: usize,
    pub images: usize,
    pub base_level: usize,
    pub base_slice: usize,
    pub swizzle: u32,
}

#[repr(C)]
pub(crate) struct Root {
    pub format: usize,
    pub width: usize,
    pub height: usize,
    pub depth: usize,
    pub levels: usize,
    pub offsets: [usize; MAX_LEVELS],
    pub pitches: [usize; MAX_LEVELS],
}

#[repr(C)]
pub(crate) struct Request {
    pub kind: usize,
    pub format: usize,
    pub level: usize,
    pub levels: usize,
    pub slice: usize,
    pub slices: usize,
    pub swizzle: u32,
    pub block_height: NonZeroU8,
    pub same_block: bool,
    pub texel_format: bool,
    pub pvrtc: bool,
    pub same_size: bool,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct View {
    pub width: usize,
    pub height: usize,
    pub depth: usize,
    pub images: usize,
    pub base_level: usize,
    pub base_slice: usize,
    pub base_offset: usize,
    pub swizzle: u32,
    pub reuse: bool,
    pub mips: MipChain,
}

fn compatible(parent: usize, kind: usize) -> bool {
    parent == kind
        || match parent {
            D2 => kind == D2_ARRAY,
            D2_ARRAY | CUBE | CUBE_ARRAY => matches!(kind, D2 | D2_ARRAY | CUBE | CUBE_ARRAY),
            D1 => kind == D1_ARRAY,
            D1_ARRAY => kind == D1,
            _ => false,
        }
}

// A range supplied by a client must fit before it can select a mip or
// contribute to a pointer. Adding start and count can wrap NSUInteger.
fn fits(start: usize, count: usize, limit: usize) -> bool {
    count != 0 && start <= limit && count <= limit - start
}

fn extent(base: usize, level: usize) -> usize {
    if level == 0 {
        base
    } else {
        (base >> level).max(1)
    }
}

impl Request {
    pub(crate) fn plan(&self, parent: &Parent, root: &Root) -> Result<View, &'static CStr> {
        if self.kind > D3 {
            return Err(c"texture type not supported (multisample array or texture buffer)");
        }
        if !compatible(parent.kind, self.kind) {
            return Err(c"texture type the texture's type has no views of");
        }
        let levels = parent.levels.max(1);
        let level_error = c"mipmap level range out of bounds";
        let base_level = parent
            .base_level
            .checked_add(self.level)
            .ok_or(level_error)?;
        if !fits(self.level, self.levels, levels)
            || !fits(base_level, self.levels, root.levels.clamp(1, MAX_LEVELS))
        {
            return Err(level_error);
        }
        let slices = if parent.kind == D3 {
            1
        } else {
            parent.images.max(1)
        };
        let slice_error = c"slice range out of bounds";
        if !fits(self.slice, self.slices, slices) {
            return Err(slice_error);
        }
        let base_slice = if parent.kind == D3 {
            0
        } else {
            parent
                .base_slice
                .checked_add(self.slice)
                .ok_or(slice_error)?
        };
        match self.kind {
            D1 | D2 | D3 if self.slices != 1 => {
                return Err(c"more than one slice for a texture type without slices");
            }
            CUBE if self.slices != 6 => return Err(c"a cube view of other than 6 slices"),
            CUBE_ARRAY if !self.slices.is_multiple_of(6) => {
                return Err(c"a cube array view of slices not a multiple of 6");
            }
            _ => {}
        }
        let swizzle = normalize_swizzle(self.swizzle);
        if swizzle == u32::MAX {
            return Err(c"swizzle channel value above 5 (not a MTLTextureSwizzle)");
        }
        if !self.same_block || (self.texel_format && !supports_blocks(self.kind, self.pvrtc)) {
            return Err(c"incompatible compressed texture view");
        }
        if !self.same_size && !(self.format == 261 && root.format == 260) {
            return Err(c"pixel format of another size");
        }
        if self.format == parent.format
            && self.level == 0
            && self.levels == levels
            && swizzle == parent.swizzle
            && self.kind == parent.kind
            && self.slice == 0
            && self.slices == slices
        {
            return Ok(View {
                reuse: true,
                ..View::default()
            });
        }

        let mut view = View {
            width: extent(root.width, base_level),
            height: extent(root.height, base_level),
            depth: if self.kind == D3 {
                (root.depth >> base_level).max(1)
            } else {
                1
            },
            images: self.slices,
            base_level,
            base_slice,
            swizzle,
            ..View::default()
        };
        // Every root level contains *all* its slices. A nested view selects
        // its absolute slice again at each level and rebases to its first byte.
        view.mips.levels = self.levels;
        for level in 0..self.levels {
            let absolute = base_level + level;
            let pitch = root.pitches[absolute];
            let rows = extent(root.height, absolute).div_ceil(self.block_height.get() as usize);
            let bytes = pitch.checked_mul(rows).ok_or(slice_error)?;
            let within_level = base_slice.checked_mul(bytes).ok_or(slice_error)?;
            let offset = root.offsets[absolute]
                .checked_add(within_level)
                .ok_or(slice_error)?;
            if level == 0 {
                view.base_offset = offset;
                view.mips.bytes = bytes;
            }
            view.mips.offsets[level] = offset.checked_sub(view.base_offset).ok_or(slice_error)?;
            view.mips.pitches[level] = pitch;
        }
        Ok(view)
    }
}
