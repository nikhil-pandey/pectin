//! CPU transfer plans and blit geometry from graphics/metal/{transfer.h,device.m} at a97cc21.
#![forbid(unsafe_code)]

use crate::texture::MAX_LEVELS;

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct BlockSize {
    pub width: u8,
    pub height: u8,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Level {
    pub capacity: usize,
    pub offset: usize,
    pub pitch: usize,
    pub pixel_bytes: usize,
    pub width: usize,
    pub height: usize,
    pub planes: usize,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Region {
    pub x: usize,
    pub y: usize,
    pub z: usize,
    pub width: usize,
    pub height: usize,
    pub depth: usize,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Strides {
    pub row: usize,
    pub plane: usize,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Transfer {
    pub texture: Strides,
    pub host: Strides,
    pub offset: usize,
    pub bytes: usize,
    pub rows: usize,
    pub planes: usize,
}

pub(crate) fn block_range(origin: usize, extent: usize, limit: usize, side: usize) -> bool {
    side != 0
        && origin < limit
        && extent != 0
        && extent <= limit - origin
        && origin.is_multiple_of(side)
        && (extent.is_multiple_of(side) || extent == limit - origin)
}

impl Region {
    // A partial block is legal only at the edge of a mip. Check in texels before rounding.
    fn covers_blocks(&self, width: usize, height: usize, block: BlockSize) -> bool {
        block_range(self.x, self.width, width, block.width.into())
            && block_range(self.y, self.height, height, block.height.into())
    }

    pub(crate) fn into_blocks(
        mut self,
        mut level: Level,
        block: BlockSize,
    ) -> Option<(Level, Self)> {
        if !self.covers_blocks(level.width, level.height, block) {
            return None;
        }
        let width = usize::from(block.width);
        let height = usize::from(block.height);
        level.width = level.width.div_ceil(width);
        level.height = level.height.div_ceil(height);
        self.x /= width;
        self.y /= height;
        self.width = self.width.div_ceil(width);
        self.height = self.height.div_ceil(height);
        Some((level, self))
    }

    fn fits(&self, width: usize, height: usize) -> bool {
        self.x <= width
            && self.width <= width - self.x
            && self.y <= height
            && self.height <= height - self.y
    }

    pub(crate) fn transfer(self, level: Level, mut host: Strides) -> Option<Transfer> {
        if self.width == 0
            || self.height == 0
            || self.depth == 0
            || !self.fits(level.width, level.height)
            || self.z >= level.planes
            || self.depth > level.planes - self.z
            || level.pixel_bytes == 0
            || level.width.checked_mul(level.pixel_bytes)? > level.pitch
        {
            return None;
        }

        let bytes = self.width.checked_mul(level.pixel_bytes)?;
        if host.row == 0 {
            host.row = bytes;
        }
        if host.row < bytes {
            return None;
        }
        let mut span = bytes.checked_add((self.height - 1).checked_mul(host.row)?)?;
        if self.depth > 1 {
            if host.plane == 0 {
                host.plane = host.row.checked_mul(self.height)?;
            }
            if host.plane < span {
                return None;
            }
            span = span.checked_add((self.depth - 1).checked_mul(host.plane)?)?;
        }
        // Metal supplies no capacity for the caller's pointer.
        if span > isize::MAX as usize {
            return None;
        }

        let texture = Strides {
            row: level.pitch,
            plane: level.pitch.checked_mul(level.height)?,
        };
        let offset = level
            .offset
            .checked_add(self.z.checked_mul(texture.plane)?)?
            .checked_add(self.y.checked_mul(texture.row)?)?
            .checked_add(self.x.checked_mul(level.pixel_bytes)?)?;
        let end = offset
            .checked_add((self.depth - 1).checked_mul(texture.plane)?)?
            .checked_add((self.height - 1).checked_mul(texture.row)?)?
            .checked_add(bytes)?;
        (end <= level.capacity).then_some(Transfer {
            texture,
            host,
            offset,
            bytes,
            rows: self.height,
            planes: self.depth,
        })
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Texture {
    pub width: usize,
    pub height: usize,
    pub images: usize,
    pub levels: usize,
    pub volume: bool,
}

#[derive(Default)]
#[repr(C)]
pub(crate) enum BlitError {
    #[default]
    None,
    Slice,
    Depth,
    TwoPlane,
    Level,
    Blocks,
    Bounds,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Blit {
    pub width: usize,
    pub height: usize,
    pub images: usize,
    pub first_image: usize,
    pub columns: usize,
    pub rows: usize,
    pub row_bytes: usize,
    pub error: BlitError,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Run {
    pub source_level: usize,
    pub destination_level: usize,
    pub levels: usize,
    pub slices: usize,
}

#[repr(C)]
pub(crate) enum RunError {
    None,
    Levels,
    Slices,
    Volume,
}

impl Texture {
    fn dimensions(self, level: usize) -> (usize, usize) {
        ((self.width >> level).max(1), (self.height >> level).max(1))
    }

    pub(crate) fn blit(
        self,
        slice: usize,
        level: usize,
        region: Region,
        block: BlockSize,
        pixel_bytes: usize,
        two_plane: bool,
    ) -> Blit {
        let images = if self.volume {
            // The depth error precedes a missing-level error. Never shift by an unchecked level.
            self.images.wrapping_shr(level as u32).max(1)
        } else {
            self.images
        };
        let mut result = Blit {
            images,
            ..Blit::default()
        };
        let slices = if self.volume { 1 } else { images };
        let depth = if self.volume { images } else { 1 };
        result.error = if slice >= slices {
            BlitError::Slice
        } else if region.z >= depth
            || region.depth > depth - region.z
            || (!self.volume && region.depth != 1)
        {
            BlitError::Depth
        } else if two_plane {
            BlitError::TwoPlane
        } else if level >= self.levels || level >= MAX_LEVELS {
            BlitError::Level
        } else {
            let (width, height) = if level == 0 {
                (self.width, self.height)
            } else {
                self.dimensions(level)
            };
            result.width = width;
            result.height = height;
            if block.width == 0
                || block.height == 0
                || (block.width > 1 && !region.covers_blocks(width, height, block))
            {
                BlitError::Blocks
            } else if !region.fits(width, height) {
                BlitError::Bounds
            } else {
                result.first_image = if self.volume { region.z } else { slice };
                result.columns = region.width.div_ceil(block.width.into());
                result.rows = region.height.div_ceil(block.height.into());
                result.row_bytes = result.columns.wrapping_mul(pixel_bytes);
                BlitError::None
            }
        };
        result
    }

    fn first_level(self, other_width: usize) -> usize {
        let mut level = 0;
        while level + 1 < self.levels.min(MAX_LEVELS) && self.dimensions(level).0 > other_width {
            level += 1;
        }
        level
    }

    pub(crate) fn matching(self, destination: Self) -> Run {
        let source_level = self.first_level(destination.width);
        let destination_level = destination.first_level(self.width);
        if self.dimensions(source_level) != destination.dimensions(destination_level) {
            return Run::default();
        }
        Run {
            source_level,
            destination_level,
            levels: (self.levels - source_level).min(destination.levels - destination_level),
            slices: if self.volume {
                1
            } else {
                self.images.min(destination.images)
            },
        }
    }
}

impl Run {
    pub(crate) fn check(
        self,
        source: Texture,
        destination: Texture,
        source_slice: usize,
        destination_slice: usize,
    ) -> RunError {
        // Preserve the native unsigned range arithmetic for explicit blits.
        if self.levels != 0
            && (self.source_level.wrapping_add(self.levels) > source.levels
                || self.destination_level.wrapping_add(self.levels) > destination.levels)
        {
            return RunError::Levels;
        }
        if self.slices == 0 {
            return RunError::None;
        }
        if source.volume {
            if source_slice != 0 || destination_slice != 0 || self.slices != 1 {
                return RunError::Volume;
            }
        } else if source_slice.wrapping_add(self.slices) > source.images
            || destination_slice.wrapping_add(self.slices) > destination.images
        {
            return RunError::Slices;
        }
        RunError::None
    }
}

#[repr(C)]
pub(crate) enum BufferError {
    None,
    Row,
    Plane,
    Bounds,
}

#[repr(C)]
pub(crate) struct BufferPlan {
    pub pitch: usize,
    pub error: BufferError,
}

impl Strides {
    pub(crate) fn buffer(
        self,
        offset: usize,
        length: usize,
        bytes: usize,
        rows: usize,
        depth: usize,
    ) -> BufferPlan {
        let pitch = if self.row == 0 { bytes } else { self.row };
        // Buffer blits require an explicit plane stride. Their native NSUInteger
        // calculations wrap, unlike the checked CPU pointer arithmetic above.
        let span = rows.wrapping_sub(1).wrapping_mul(pitch).wrapping_add(bytes);
        let extent = depth
            .wrapping_sub(1)
            .wrapping_mul(self.plane)
            .wrapping_add(span);
        let error = if pitch < bytes {
            BufferError::Row
        } else if depth > 1 && self.plane < span {
            BufferError::Plane
        } else if offset > length || extent > length - offset {
            BufferError::Bounds
        } else {
            BufferError::None
        };
        BufferPlan { pitch, error }
    }
}

#[repr(C)]
pub(crate) struct Span {
    pub offset: usize,
    pub length: usize,
}

impl Level {
    pub(crate) fn blit_span(
        self,
        x: usize,
        y: usize,
        bytes: usize,
        rows: usize,
        block: BlockSize,
    ) -> Span {
        // y runs through all images. Round each image to whole block rows separately.
        let height = self.height.max(1);
        let block_height = usize::from(block.height).max(1);
        let row = (y / height)
            .wrapping_mul(height.div_ceil(block_height))
            .wrapping_add(y % height / block_height);
        let column = x / usize::from(block.width).max(1);
        Span {
            offset: self
                .offset
                .wrapping_add(row.wrapping_mul(self.pitch))
                .wrapping_add(column.wrapping_mul(self.pixel_bytes)),
            length: rows
                .wrapping_sub(1)
                .wrapping_mul(self.pitch)
                .wrapping_add(bytes),
        }
    }
}
