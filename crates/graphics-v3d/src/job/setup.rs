//! Tile storage and render-target setup for the native V3D 7.1 packet encoder.
//! Derived from mfv3d_job.c and Mesa 26.3.2 v3dv_cmd_buffer.c,
//! v3dvx_formats.c and v3d_job.c. See third_party/licenses/mesa.txt.

use super::format::*;
#[cfg(any(not(test), native_device_test, not(feature = "hosted")))]
use super::render::Target;
use super::render::{Job, Pool};
use super::{Surface, align, blocks};

pub(crate) const MAX_LAYERS: u32 = 256;
pub(crate) const MAX_TARGETS: usize = 8;

// The tile buffer holds 4, 8 or 16 bytes per pixel per sample. The internal
// BPP class is the number of doublings from the 32-bit baseline.
pub(super) fn bpp_class(format: u32) -> u32 {
    match format {
        RGBA32F | RGBA32_UINT | RGBA32_SINT => 2,
        RGBA16F | RG32F | BGR10A2_UNORM | RGB10A2_UNORM | RG11B10F | RGBA8_SRGB | BGRA8_SRGB
        | RGBA16_UINT | RGBA16_SINT | RG32_UINT | RG32_SINT | RGB10A2_UINT | RGBA16_UNORM
        | RGBA16_SNORM => 1,
        _ => 0,
    }
}

pub(crate) struct Tiles {
    pub targets: u32,
    pub max_bpp: u32,
    pub total_bytes: u32,
    pub msaa: bool,
}

impl Tiles {
    pub(crate) fn simple(color: Option<&Surface>, second: bool) -> Self {
        let wide = color.is_some_and(|s| matches!(s.format, RGBA16F | BGR10A2_UNORM));
        Self {
            targets: 1 + u32::from(second),
            max_bpp: u32::from(wide),
            total_bytes: 4 + 4 * u32::from(wide) + 4 * u32::from(second),
            msaa: false,
        }
    }

    #[cfg(any(not(test), native_device_test, not(feature = "hosted")))]
    pub(crate) fn valid(targets: u32, width: u32, height: u32, samples: u32, layers: u32) -> bool {
        targets <= MAX_TARGETS as u32
            && width > 0
            && height > 0
            && matches!(samples, 1 | 4)
            && layers <= MAX_LAYERS
            && (layers <= 1 || samples == 1)
    }

    #[cfg(any(not(test), native_device_test, not(feature = "hosted")))]
    pub(crate) fn general(targets: &[Target], samples: u32) -> Self {
        let mut config = Self {
            targets: 0,
            max_bpp: 0,
            total_bytes: 0,
            msaa: samples == 4,
        };
        for (index, target) in targets.iter().enumerate() {
            if !target.surf.bo.is_null() {
                let class = bpp_class(target.surf.format);
                config.targets = index as u32 + 1;
                config.total_bytes += 4 << class;
                config.max_bpp = config.max_bpp.max(class);
            }
        }
        config
    }
}

pub(crate) struct Storage {
    pub tiles: u32,
    pub bcl: u32,
    pub rcl: u32,
    pub indirect: u32,
    pub tile_alloc: u32,
    pub tile_state: u32,
}

impl Job {
    pub(crate) fn storage(&mut self, pool: &Pool, readahead: u32) -> Storage {
        self.draw_tiles_x = blocks(self.width, self.tile_w);
        self.draw_tiles_y = blocks(self.height, self.tile_h);
        let tiles = self
            .draw_tiles_x
            .wrapping_mul(self.draw_tiles_y)
            .wrapping_mul(self.layers);
        // Each further layer includes a tile-list base, a generic list
        // pointer and up to 256 supertile packets.
        let bcl = if pool.bcl_size != 0 {
            pool.bcl_size
        } else {
            64 * 1024
        };
        let indirect = if pool.indirect_size != 0 {
            pool.indirect_size
        } else {
            256 * 1024
        };
        let rcl = 64 * 1024 + (self.layers - 1) * 1024;
        Storage {
            tiles,
            bcl: bcl.wrapping_add(readahead),
            rcl: rcl.wrapping_add(readahead),
            indirect: indirect.wrapping_add(readahead),
            tile_alloc: align(tiles.wrapping_mul(64), 4096).wrapping_add(8192 + 512 * 1024),
            tile_state: tiles.wrapping_mul(256),
        }
    }
}

impl Job {
    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn can_call(&self, part: &Job) -> bool {
        let target = &part.rt[0];
        let a = &self.color;
        let b = &target.surf;
        if self.failed
            || self.general
            || !self.has_color
            || self.has_color1
            || self.has_copy
            || self.has_zs
            || part.failed
            || !part.general
            || part.nrt != 1
            || part.layers != 1
            || part.msaa
            || part.has_zs
            || part.draw_count == 0
            || !part.render_bbox_only
            || target.load != super::render::LOAD
            || !target.store
            || !target.resolve.bo.is_null()
            || a.bo.is_null()
            || b.bo.is_null()
        {
            return false;
        }
        matches!(a.format, RGBA8_UNORM | BGRA8_UNORM | RGBA16F)
            && a.format == b.format
            && a.offset == b.offset
            && a.stride == b.stride
            && a.tiling == b.tiling
            && self.width == part.width
            && self.height == part.height
            && self.tile_w == part.tile_w
            && self.tile_h == part.tile_h
            && part.bb_x1 > part.bb_x0
            && part.bb_y1 > part.bb_y0
            && self.has_room(1024, 4096)
            && part.has_room(64, 0)
    }
}
