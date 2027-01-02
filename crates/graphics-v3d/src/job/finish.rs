//! Render-list packets for V3D 7.1. Adapted from mfv3d_job.c, Mesa 26.3.2
//! v3dx_rcl.c, v3dvx_cmd_buffer.c, v3d_util.c and v3d_packet.xml.
//! See third_party/licenses/mesa.txt.

use super::blocks;
use super::format::*;
use super::pack::Commands;
use super::render::{Grid, Job, LOAD, Rect};
use super::target::TargetConfig;
use super::tile::TileList;

pub(crate) struct Frame<'a> {
    pub job: &'a Job,
    pub grid: Grid,
    pub tiles: &'a TileList,
    pub tile_base: u32,
    pub indirect_base: u32,
}

pub(crate) struct Rendered {
    pub bounds: Rect,
    pub emitted: u32,
    pub total: u32,
}

#[derive(Clone, Copy)]
struct Range {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

impl Commands<'_> {
    pub(crate) fn flush(&mut self) {
        self.emit(&[4]); // Cap the binned tile lists with a return.
    }

    fn target(&mut self, index: u8, config: TargetConfig, job: &Job, base: u32) -> u32 {
        // Stride counts 128-bit units per two rows.
        let stride = (job.tile_w << config.class) / 2;
        let fields = 2
            | (u32::from(index) << 3)
            | (base << 7)
            | ((stride - 1) << 18)
            | (config.class << 25)
            | (u32::from(config.clamping) << 27);
        // The three target config packets carry 32, 40 and 56 clear bits.
        let [low, mid, high, top] = config.clear;
        let mut packet = [121; 9];
        packet[1..5].copy_from_slice(&fields.to_le_bytes());
        packet[5..].copy_from_slice(&low.to_le_bytes());
        self.emit(&packet);
        if config.class >= 1 {
            packet[1] = 3 | (index << 3);
            packet[2..4].fill(0);
            packet[4..8].copy_from_slice(&mid.to_le_bytes());
            packet[8] = high as u8;
            self.emit(&packet);
        }
        if config.class >= 2 {
            packet[1] = 4 | (index << 3);
            packet[2..5].copy_from_slice(&high.to_le_bytes()[1..]);
            packet[5..].copy_from_slice(&top.to_le_bytes());
            self.emit(&packet);
        }
        base + job.tile_h * stride / 8
    }

    fn configure(&mut self, job: &Job, xr_scale: fn(f64) -> f64) {
        let count = if job.general {
            job.nrt.max(1)
        } else {
            1 + u32::from(job.has_color1)
        };
        let depth = match job.zs_format {
            D24S8 if job.has_zs => 1,
            D16 if job.has_zs => 2,
            _ => 0,
        };
        let early_clear = job.has_zs && job.zs.iter().all(|zs| !zs.load && !zs.store);
        let flags = (u32::from(job.msaa) << 2)
            | (1 << 6)
            | (depth << 7)
            | (u32::from(early_clear) << 11)
            | ((job.tile_w.trailing_zeros() - 3) << 12)
            | ((job.tile_h.trailing_zeros() - 3) << 15);
        // COMMON must be first, ZS_CLEAR_VALUES last.
        let mut common = [121, ((count - 1) << 4) as u8, 0, 0, 0, 0, 0, 0, 0];
        common[2..4].copy_from_slice(&(job.width as u16).to_le_bytes());
        common[4..6].copy_from_slice(&(job.height as u16).to_le_bytes());
        common[6..].copy_from_slice(&flags.to_le_bytes()[..3]);
        self.emit(&common);
        if job.general {
            let mut base = 0;
            for i in 0..count as usize {
                // Preserve empty slots so shader output n always selects target n.
                let target = &job.rt[i];
                let format = if job.nrt == 0 || target.surf.bo.is_null() {
                    RGBA8_UNORM
                } else {
                    target.surf.format
                };
                let clear = if job.nrt == 0 { [0.0; 4] } else { target.clear };
                base = self.target(
                    i as u8,
                    TargetConfig::general(format, clear, xr_scale),
                    job,
                    base,
                );
            }
        } else {
            let format = if job.has_color {
                job.color.format
            } else {
                RGBA8_UNORM
            };
            let first = TargetConfig::simple(format, job.clear_color, xr_scale);
            let base = self.target(0, first, job, 0);
            if job.has_color1 {
                self.target(1, TargetConfig::second(job.color1.format), job, base);
            }
        }
        let (z, stencil) = if job.has_zs {
            (job.clear_depth, job.clear_stencil)
        } else {
            (1.0, 0)
        };
        let [a, b, c, d] = z.to_le_bytes();
        self.emit(&[121, 1, stencil, a, b, c, d, 0, 0]);
        self.emit(&[126, 4]); // Auto-chained tile lists with the binner's initial 64-byte block.
    }

    fn tile_base(&mut self, address: u32) {
        let [a, b, c, d] = address.to_le_bytes();
        self.emit(&[123, a, b, c, d]);
    }

    fn grid(&mut self, job: &Job, grid: &Grid) {
        let mut packet = [
            122,
            (grid.width - 1) as u8,
            (grid.height - 1) as u8,
            grid.columns as u8,
            grid.rows as u8,
            0,
            0,
            0,
            0,
        ];
        let size = job.draw_tiles_x | (job.draw_tiles_y << 12);
        packet[5..8].copy_from_slice(&size.to_le_bytes()[..3]);
        self.emit(&packet);
        // GFXH-1742 requires two dummy stores around the initial clear.
        for first in [true, false] {
            self.emit(&[124, 0, 0, 0]); // TILE_COORDINATES
            self.emit(&[26]); // END_OF_LOADS
            self.empty_store();
            if first {
                self.emit(&[25]); // CLEAR_RENDER_TARGETS
            }
            self.emit(&[27]); // END_OF_TILE_MARKER
        }
        self.emit(&[19]); // FLUSH_VCD_CACHE
    }

    fn coordinate(&mut self, x: u32, y: u32) {
        self.emit(&[23, x as u8, y as u8]);
    }
}

impl Frame<'_> {
    fn all_load(&self) -> bool {
        if self.job.general {
            self.job.rt[..self.job.nrt as usize].iter().all(|rt| {
                rt.surf.bo.is_null()
                    || (rt.load == LOAD && (!self.job.msaa || rt.resolve.bo.is_null()))
            })
        } else {
            self.job.load == LOAD
        }
    }

    fn range(&self, all_load: bool) -> Range {
        let job = self.job;
        let full = Range {
            x0: 0,
            y0: 0,
            x1: self.grid.columns,
            y1: self.grid.rows,
        };
        // Restrict rendering only when skipped tiles retain their memory contents.
        if !job.render_bbox_only || !all_load || job.zs.iter().any(|zs| zs.store && !zs.load) {
            return full;
        }
        if job.bb_x1 <= job.bb_x0 || job.bb_y1 <= job.bb_y0 {
            return Range {
                x1: 1,
                y1: 1,
                ..full
            };
        }
        let w = self.grid.width * job.tile_w;
        let h = self.grid.height * job.tile_h;
        Range {
            x0: job.bb_x0 / w,
            y0: job.bb_y0 / h,
            x1: blocks(job.bb_x1, w).min(full.x1),
            y1: blocks(job.bb_y1, h).min(full.y1),
        }
    }

    fn list(&self, rcl: &mut Commands<'_>, indirect: &mut Commands<'_>, layer: u32, covered: bool) {
        let start = self.tiles.emit(self.job, indirect, layer, covered);
        let mut branch = [0; 9];
        branch[0] = 20; // START_ADDRESS_OF_GENERIC_TILE_LIST
        branch[1..5].copy_from_slice(&self.indirect_base.wrapping_add(start).to_le_bytes());
        branch[5..].copy_from_slice(
            &self
                .indirect_base
                .wrapping_add(indirect.offset as u32)
                .to_le_bytes(),
        );
        rcl.emit(&branch);
    }

    // Render touched tiles that still need loads first, then the ones that
    // draws overwrite entirely. Each group gets its own generic tile list.
    fn covered(&self, rcl: &mut Commands<'_>, indirect: &mut Commands<'_>) -> u32 {
        let mut emitted = 0;
        for covered in [false, true] {
            let mut first = true;
            for index in 0..self.grid.columns * self.grid.rows {
                let full = self.job.cover_full[index as usize / 32] & (1 << (index % 32)) != 0;
                if !self.job.touched(index) || full != covered {
                    continue;
                }
                if first {
                    if emitted != 0 {
                        rcl.tile_base(self.tile_base);
                    }
                    self.list(rcl, indirect, 0, covered);
                    first = false;
                }
                rcl.coordinate(index % self.grid.columns, index / self.grid.columns);
                emitted += 1;
            }
        }
        emitted
    }

    fn sparse(&self, rcl: &mut Commands<'_>, range: &mut Range) -> u32 {
        let mut bounds = Range {
            x0: self.grid.columns,
            y0: self.grid.rows,
            x1: 0,
            y1: 0,
        };
        let mut emitted = 0;
        for y in range.y0..range.y1 {
            for x in range.x0..range.x1 {
                if !self.job.touched(y * self.grid.columns + x) {
                    continue;
                }
                bounds.x0 = bounds.x0.min(x);
                bounds.y0 = bounds.y0.min(y);
                bounds.x1 = bounds.x1.max(x + 1);
                bounds.y1 = bounds.y1.max(y + 1);
                rcl.coordinate(x, y);
                emitted += 1;
            }
        }
        if emitted == 0 {
            // Even a fully clipped job needs one coordinate.
            rcl.coordinate(range.x0, range.y0);
            range.x1 = range.x0 + 1;
            range.y1 = range.y0 + 1;
            return 1;
        }
        *range = bounds;
        emitted
    }

    pub(crate) fn render(
        &self,
        rcl: &mut Commands<'_>,
        indirect: &mut Commands<'_>,
        xr_scale: fn(f64) -> f64,
    ) -> Rendered {
        let job = self.job;
        rcl.configure(job, xr_scale);
        rcl.tile_base(self.tile_base);
        rcl.grid(job, &self.grid);

        let all_load = self.all_load();
        let mut range = self.range(all_load);
        let layers = if job.general { job.layers.max(1) } else { 1 };
        let cover = job.cover_usable();
        let mut emitted = if cover {
            self.covered(rcl, indirect)
        } else {
            0
        };
        if emitted == 0 {
            self.list(rcl, indirect, 0, false);
            // General passes keep the normal load/store list. Only skip
            // coordinates when every draw gave a conservative coverage mask.
            let sparse = job.general
                && job.tile_cover
                && job.render_bbox_only
                && all_load
                && !job.has_zs
                && !job.msaa
                && layers == 1
                && job.nrt == 1
                && job.draw_count != 0
                && job.cover_draws == job.draw_count;
            if sparse {
                emitted = self.sparse(rcl, &mut range);
            } else {
                for layer in 0..layers {
                    if layer != 0 {
                        let offset = (64 * layer)
                            .wrapping_mul(job.draw_tiles_x)
                            .wrapping_mul(job.draw_tiles_y);
                        rcl.tile_base(self.tile_base.wrapping_add(offset));
                        self.list(rcl, indirect, layer, false);
                    }
                    for y in range.y0..range.y1 {
                        for x in range.x0..range.x1 {
                            rcl.coordinate(x, y);
                        }
                    }
                }
                emitted = range
                    .x1
                    .wrapping_sub(range.x0)
                    .wrapping_mul(range.y1.wrapping_sub(range.y0))
                    .wrapping_mul(layers);
            }
        }
        rcl.emit(&[13]); // END_OF_RENDERING

        let mut bounds = Rect::default();
        if job.general
            && job.render_bbox_only
            && all_load
            && !cover
            && layers == 1
            && range.x0 < range.x1
            && range.y0 < range.y1
        {
            let w = self.grid.width * job.tile_w;
            let h = self.grid.height * job.tile_h;
            bounds = Rect {
                x0: (range.x0 * w) as i32,
                y0: (range.y0 * h) as i32,
                x1: (range.x1 * w).min(job.width) as i32,
                y1: (range.y1 * h).min(job.height) as i32,
            };
        }
        Rendered {
            bounds,
            emitted,
            total: self.grid.columns * self.grid.rows * layers,
        }
    }
}
