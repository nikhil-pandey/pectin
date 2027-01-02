//! CPU transfer plans and blit geometry from graphics/metal/{transfer.h,device.m} at a97cc21.
//! Host access, TFU jobs and GPU byte dispatches follow device.m at 3b4a9627.
#![forbid(unsafe_code)]

use crate::sampling::Storage;
use crate::texture::{MAX_LEVELS, level_images};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct BlockSize {
    pub width: u8,
    pub height: u8,
}

// The offset includes the view's selected mip and first slice. The logical
// width excludes padding at the end of each row.
struct Level {
    capacity: usize,
    offset: usize,
    pitch: usize,
    pixel_bytes: usize,
    width: usize,
    height: usize,
    planes: usize,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Region {
    pub x: usize,
    pub y: usize,
    pub z: usize,
    pub width: usize,
    pub height: usize,
    pub depth: usize,
}

#[derive(Clone, Copy, Default)]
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

impl Transfer {
    // The planner checked both spans. Preserve memcpy order across rows and
    // planes, combining rows only when both sides are tightly packed.
    pub(crate) fn copy_rows(&self, upload: bool, mut copy: impl FnMut(usize, usize, usize)) {
        let (bytes, rows) = if self.bytes == self.texture.row && self.bytes == self.host.row {
            (self.bytes * self.rows, 1)
        } else {
            (self.bytes, self.rows)
        };
        for z in 0..self.planes {
            for y in 0..rows {
                let texture = self.offset + z * self.texture.plane + y * self.texture.row;
                let host = z * self.host.plane + y * self.host.row;
                if upload {
                    copy(texture, host, bytes);
                } else {
                    copy(host, texture, bytes);
                }
            }
        }
    }
}

#[repr(C)]
pub(crate) struct HostTexture<'a> {
    pub storage: Storage<'a>,
    pub capacity: usize,
    pub base_offset: usize,
    pub pixel_bytes: usize,
    pub images: usize,
    pub block: BlockSize,
    pub volume: bool,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct HostTransfer {
    pub plan: Transfer,
    pub region: Region,
}

impl HostTexture<'_> {
    pub(crate) fn access(
        self,
        index: usize,
        slice: usize,
        mut region: Region,
        host: Strides,
    ) -> Option<HostTransfer> {
        let mip = self.storage.level(index)?;
        if self.volume {
            if slice != 0 {
                return None;
            }
        } else {
            if region.z != 0 || region.depth > 1 {
                return None;
            }
            region.z = slice;
            region.depth = 1;
        }
        let mut level = Level {
            capacity: self.capacity,
            offset: self.base_offset.checked_add(mip.offset)?,
            pitch: mip.pitch,
            pixel_bytes: self.pixel_bytes,
            width: mip.width.max(1),
            height: mip.height.max(1),
            planes: level_images(self.images, self.volume, index),
        };
        if self.block.width > 1 {
            (level, region) = region.into_blocks(level, self.block)?;
        }
        Some(HostTransfer {
            plan: region.transfer(level, host)?,
            region,
        })
    }
}

fn block_range(origin: usize, extent: usize, limit: usize, side: usize) -> bool {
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

    fn into_blocks(mut self, mut level: Level, block: BlockSize) -> Option<(Level, Self)> {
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

    fn transfer(self, level: Level, mut host: Strides) -> Option<Transfer> {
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
    pub base_image: bool,
    pub tfu: bool,
    pub buffer: BufferPlan,
}

impl Blit {
    pub(crate) fn with_buffer(mut self, region: Option<&BufferRegion>, depth: usize) -> Self {
        // The texture error always precedes buffer pitch and capacity errors.
        if let Some(region) = region
            && matches!(self.error, BlitError::None)
        {
            self.buffer = region.strides.buffer(
                region.offset,
                region.length,
                self.row_bytes,
                self.rows,
                depth,
            );
        }
        self
    }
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
        let images = level_images(self.images, self.volume, level);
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
                result.base_image = level == 0 && result.first_image == 0 && region.depth <= 1;
                result.tfu =
                    result.base_image && region.x == 0 && region.y == 0 && pixel_bytes == 4;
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
        // Check the whole run before native code shifts dimensions or indexes a slice.
        let exceeds =
            |start: usize, count: usize, limit: usize| start > limit || count > limit - start;
        if self.levels != 0
            && (exceeds(
                self.source_level,
                self.levels,
                source.levels.min(MAX_LEVELS),
            ) || exceeds(
                self.destination_level,
                self.levels,
                destination.levels.min(MAX_LEVELS),
            ))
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
        } else if exceeds(source_slice, self.slices, source.images)
            || exceeds(destination_slice, self.slices, destination.images)
        {
            return RunError::Slices;
        }
        RunError::None
    }
}

#[derive(Default)]
#[repr(C)]
pub(crate) enum BufferError {
    #[default]
    None,
    Row,
    Plane,
    Bounds,
}

#[repr(C)]
pub(crate) struct BufferRegion {
    pub strides: Strides,
    pub offset: usize,
    pub length: usize,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct BufferPlan {
    pub pitch: usize,
    pub error: BufferError,
}

impl Strides {
    fn buffer(
        self,
        offset: usize,
        length: usize,
        bytes: usize,
        rows: usize,
        depth: usize,
    ) -> BufferPlan {
        let pitch = if self.row == 0 { bytes } else { self.row };
        // Buffer blits require an explicit plane stride. A wrapped span cannot
        // fit in a plane or a buffer, even when the final row is tightly packed.
        let span = rows
            .checked_sub(1)
            .and_then(|count| count.checked_mul(pitch))
            .and_then(|last_row| last_row.checked_add(bytes));
        let extent = depth
            .checked_sub(1)
            .and_then(|count| count.checked_mul(self.plane))
            .and_then(|last_plane| last_plane.checked_add(span?));
        let error = if pitch < bytes {
            BufferError::Row
        } else if depth > 1 && span.is_none_or(|size| self.plane < size) {
            BufferError::Plane
        } else if offset > length || extent.is_none_or(|size| size > length - offset) {
            BufferError::Bounds
        } else {
            BufferError::None
        };
        BufferPlan { pitch, error }
    }
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct BlitMemory {
    pub offset: usize,
    pub length: usize,
    pub pitch: usize,
    pub valid: bool,
}

impl Storage<'_> {
    pub(crate) fn blit_memory(
        &self,
        index: usize,
        region: BlitRows,
        block: BlockSize,
    ) -> Option<BlitMemory> {
        let mip = self.level(index)?;
        let BlitRows {
            x,
            y,
            bytes,
            rows,
            pixel_bytes,
        } = region;
        // y runs through all images. Round each image to whole block rows separately.
        let height = mip.height.max(1);
        let block_height = usize::from(block.height).max(1);
        let row = (y / height)
            .wrapping_mul(height.div_ceil(block_height))
            .wrapping_add(y % height / block_height);
        let column = x / usize::from(block.width).max(1);
        Some(BlitMemory {
            offset: mip
                .offset
                .wrapping_add(row.wrapping_mul(mip.pitch))
                .wrapping_add(column.wrapping_mul(pixel_bytes)),
            length: rows
                .wrapping_sub(1)
                .wrapping_mul(mip.pitch)
                .wrapping_add(bytes),
            pitch: mip.pitch,
            valid: true,
        })
    }
}

#[repr(C)]
pub(crate) struct BlitRows {
    pub x: usize,
    pub y: usize,
    pub bytes: usize,
    pub rows: usize,
    pub pixel_bytes: usize,
}

#[repr(C)]
pub(crate) struct GpuMemory {
    pub handle: u32,
    pub address: u32,
    pub offset: usize,
    pub pitch: usize,
}

impl GpuMemory {
    fn mapped(&self) -> bool {
        self.handle != 0 && self.address != 0
    }

    fn texture_address(&self) -> Option<u32> {
        // Add the view or IOSurface displacement at native width before
        // checking that the resulting TFU address fits its register.
        let address = (self.address as usize).wrapping_add(self.offset);
        let address = u32::try_from(address).ok()?;
        (self.mapped() && address.is_multiple_of(64)).then_some(address)
    }
}

// PectinTfuJob in drivers/gpu/jobs.h. A zero configuration declines the job.
#[repr(C)]
#[derive(Default)]
pub(crate) struct TfuJob {
    pub icfg: u32,
    pub iia: u32,
    pub iis: u32,
    pub ica: u32,
    pub iua: u32,
    pub ioa: u32,
    pub ios: u32,
    pub ioc: u32,
    pub coef: [u32; 4],
}

impl TfuJob {
    // The TFU consumes 32-bit pixels and pitches measured in words.
    pub(crate) fn raster(
        source: u32,
        destination: u32,
        source_pitch: usize,
        destination_pitch: usize,
        width: u32,
        height: u32,
    ) -> Self {
        Self {
            icfg: 101 << 16,
            iia: source,
            iis: (source_pitch >> 2) as u32,
            ioa: destination,
            ios: (height << 16) | width,
            ioc: ((destination_pitch >> 2) as u32) << 16,
            ..Self::default()
        }
    }

    pub(crate) fn texture(
        source: GpuMemory,
        destination: GpuMemory,
        width: usize,
        height: usize,
    ) -> Option<Self> {
        Some(Self::raster(
            source.texture_address()?,
            destination.texture_address()?,
            source.pitch,
            destination.pitch,
            width as u32,
            height as u32,
        ))
    }

    pub(crate) fn buffer(source: GpuMemory, destination: GpuMemory, size: usize) -> Option<Self> {
        if !source.mapped()
            || !destination.mapped()
            || size < 1024
            || (source.offset | destination.offset | size) & 3 != 0
        {
            return None;
        }
        // Preserve the buffer selector's 32-bit pixel count and address sums.
        let pixels = (size >> 2) as u32;
        let width = [1024, 256, 64]
            .into_iter()
            .find(|&width| pixels >= width && pixels.is_multiple_of(width))?;
        let height = pixels / width;
        if height > 16384 {
            return None;
        }
        let pitch = width as usize * 4;
        Some(Self::raster(
            source.address.wrapping_add(source.offset as u32),
            destination.address.wrapping_add(destination.offset as u32),
            pitch,
            pitch,
            width,
            height,
        ))
    }
}

const MAX_GROUPS: usize = 65535;
const WORDS_PER_GROUP: usize = 64;

#[repr(C)]
pub(crate) struct ByteRange {
    pub offset: usize,
    pub length: usize,
}

#[repr(C)]
pub(crate) struct Fill {
    pub offset: usize,
    pub words: usize,
    pub parameters: [u32; 4],
    pub next: ByteRange,
}

impl ByteRange {
    pub(crate) fn fits(&self, capacity: usize) -> bool {
        self.offset <= capacity && self.length <= capacity - self.offset
    }

    pub(crate) fn fill(self, value: u8) -> Fill {
        // Bind the word containing the first byte. A full dispatch ends on
        // a word boundary, so only the first dispatch can have a leading gap.
        let head = self.offset & 3;
        let bytes = self.length.min(MAX_GROUPS * WORDS_PER_GROUP * 4 - head);
        Fill {
            offset: self.offset - head,
            words: (head + bytes).div_ceil(4),
            parameters: [head as u32, bytes as u32, u32::from_ne_bytes([value; 4]), 0],
            next: ByteRange {
                offset: self.offset.wrapping_add(bytes),
                length: self.length - bytes,
            },
        }
    }
}

#[repr(C)]
pub(crate) struct CopyRows {
    pub destination: usize,
    pub destination_pitch: usize,
    pub source: usize,
    pub source_pitch: usize,
    pub bytes: usize,
    pub rows: usize,
}

#[repr(C)]
pub(crate) struct CopyChunk {
    pub destination: usize,
    pub source: usize,
    pub parameters: [u32; 8],
    pub next_row: usize,
    pub next_column: usize,
}

impl CopyRows {
    pub(crate) fn chunk(&self, row: usize, column: usize) -> CopyChunk {
        // Keep the original column limit. Allow up to three leading bytes
        // for each row's unaligned start in mfcs_copy_bytes.metal.
        const MAX_BYTES: usize = (16 << 20) - 1024;
        let pitch = self.destination_pitch.max(self.source_pitch);
        let max_rows = (1_usize << 31)
            .checked_div(pitch)
            .unwrap_or(MAX_GROUPS)
            .clamp(1, MAX_GROUPS);
        let rows = self.rows.saturating_sub(row).min(max_rows);
        let bytes = self.bytes.saturating_sub(column).min(MAX_BYTES);
        let address = |base: usize, pitch: usize| {
            base.wrapping_add(row.wrapping_mul(pitch))
                .wrapping_add(column)
        };
        let dst = address(self.destination, self.destination_pitch);
        let src = address(self.source, self.source_pitch);
        let (next_row, next_column) = if column + bytes == self.bytes {
            (row + rows, 0)
        } else {
            (row, column + bytes)
        };
        CopyChunk {
            destination: dst & !3,
            source: src & !3,
            parameters: [
                (dst & 3) as u32,
                (src & 3) as u32,
                bytes as u32,
                rows as u32,
                self.destination_pitch as u32,
                self.source_pitch as u32,
                (3 + bytes).div_ceil(4) as u32,
                0,
            ],
            next_row,
            next_column,
        }
    }
}
