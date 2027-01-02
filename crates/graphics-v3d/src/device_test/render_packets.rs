//! Expected V3D 7.1 binning and rendering streams from job_reference.inc
//! at da5541d7 and Mesa 26.3.2 v3dvx_cmd_buffer.c and v3d_packet.xml.
//! See third_party/licenses/mesa.txt.
use super::{Reference, clear};
use crate::job::Surface;
use crate::job_ffi::render::tests::expected_grid;
use crate::mesa_packets::*;

// SAFETY: job_packets.h exposes the exact Mesa functions. Every call
// uses a tile width from 8 through 64 and an internal BPP class in 0..=2.
unsafe extern "C" {
    safe static pectin_mesa_log2_tile_size: extern "C" fn(u32) -> u8;
    safe static pectin_mesa_bpp_words: extern "C" fn(u32) -> u32;
    safe static pectin_mesa_row_stride: extern "C" fn(u32, u32) -> u32;
}

impl Reference {
    pub(super) fn prologue(&mut self) {
        let job = &self.state;
        self.bcl.write(
            &NumberOfLayers {
                number_of_layers: job.layers,
                ..NumberOfLayers::default()
            }
            .pack(),
        );
        self.bcl.write(
            &TileBinningModeCfg {
                width_in_pixels: job.width,
                height_in_pixels: job.height,
                log2_tile_width: pectin_mesa_log2_tile_size(job.tile_w).into(),
                log2_tile_height: pectin_mesa_log2_tile_size(job.tile_h).into(),
                ..TileBinningModeCfg::default()
            }
            .pack(),
        );
        self.bcl.write(&FlushVcdCache::default().pack());
        self.bcl.write(&OcclusionQueryCounter::default().pack());
        self.bcl.write(&StartTileBinning::default().pack());
        self.state.draws_at = self.bcl.offset as u32;
    }

    fn configure(&mut self) {
        let job = &self.state;
        let targets = if job.general {
            job.nrt.max(1)
        } else {
            1 + u32::from(job.has_color1)
        };
        self.rcl.write(
            &TileRenderingModeCfgCommon {
                early_z_disable: true,
                internal_depth_type: match job.zs_format {
                    6 => 1,
                    7 => 2,
                    _ => 0,
                },
                early_depth_stencil_clear: job.has_zs && job.zs.iter().all(|t| !t.load && !t.store),
                image_width_pixels: job.width,
                image_height_pixels: job.height,
                number_of_render_targets: targets,
                multisample_mode_4x: job.msaa,
                log2_tile_width: pectin_mesa_log2_tile_size(job.tile_w).into(),
                log2_tile_height: pectin_mesa_log2_tile_size(job.tile_h).into(),
                ..TileRenderingModeCfgCommon::default()
            }
            .pack(),
        );
        let mut base = 0;
        for index in 0..targets {
            // Even an empty general-pass slot gets an RGBA8 entry. The
            // simple MRT fixture always clears its two tile targets to zero.
            let (format, color) = if job.general {
                let target = &job.rt[index as usize];
                (
                    if target.surf.bo.is_null() {
                        1
                    } else {
                        target.surf.format
                    },
                    target.clear,
                )
            } else if index == 1 {
                (job.color1.format, [0.0; 4])
            } else if job.color.format == 3 {
                (3, [0.0; 4])
            } else {
                (job.color.format, job.clear_color.map(f64::from))
            };
            let class = clear::class(format);
            let [lo, mid, hi, top] = clear::clear(format, color);
            let stride = pectin_mesa_row_stride(job.tile_w, pectin_mesa_bpp_words(class));
            self.rcl.write(
                &TileRenderingModeCfgRenderTargetPart1 {
                    clear_color_low_bits: lo,
                    internal_bpp: class,
                    internal_type_and_clamping: clear::clamp(format),
                    stride,
                    base_address: base,
                    render_target_number: index,
                    ..TileRenderingModeCfgRenderTargetPart1::default()
                }
                .pack(),
            );
            base += job.tile_h * stride / 8;
            if class >= 1 {
                self.rcl.write(
                    &TileRenderingModeCfgRenderTargetPart2 {
                        clear_color_mid_bits: u64::from(mid) | (u64::from(hi & 255) << 32),
                        render_target_number: index,
                        ..TileRenderingModeCfgRenderTargetPart2::default()
                    }
                    .pack(),
                );
            }
            if class == 2 {
                self.rcl.write(
                    &TileRenderingModeCfgRenderTargetPart3 {
                        clear_color_top_bits: u64::from(hi >> 8) | (u64::from(top) << 24),
                        render_target_number: index,
                        ..TileRenderingModeCfgRenderTargetPart3::default()
                    }
                    .pack(),
                );
            }
        }
        self.rcl.write(
            &TileRenderingModeCfgZsClearValues {
                z_clear_value: job.clear_depth,
                stencil_clear_value: u32::from(job.clear_stencil),
                ..TileRenderingModeCfgZsClearValues::default()
            }
            .pack(),
        );
        self.rcl.write(
            &TileListInitialBlockSize {
                use_auto_chained_tile_lists: true,
                ..TileListInitialBlockSize::default()
            }
            .pack(),
        );
    }

    fn layer_base(&mut self, layer: u32) {
        let stride = self.state.draw_tiles_x * self.state.draw_tiles_y * 64;
        self.rcl.write(
            &MulticoreRenderingTileListSetBase {
                address: self.buffers[3].offset + layer * stride,
                ..MulticoreRenderingTileListSetBase::default()
            }
            .pack(),
        );
    }

    fn initial_clear(&mut self, [w, h, columns, rows]: [u32; 4]) {
        self.layer_base(0);
        self.rcl.write(
            &MulticoreRenderingSupertileCfg {
                number_of_bin_tile_lists: 1,
                total_frame_width_in_tiles: self.state.draw_tiles_x,
                total_frame_height_in_tiles: self.state.draw_tiles_y,
                supertile_width_in_tiles: w,
                supertile_height_in_tiles: h,
                total_frame_width_in_supertiles: columns,
                total_frame_height_in_supertiles: rows,
                ..MulticoreRenderingSupertileCfg::default()
            }
            .pack(),
        );
        // GFXH-1742 requires two dummy stores.
        for first in [true, false] {
            self.rcl.write(&TileCoordinates::default().pack());
            self.rcl.write(&EndOfLoads::default().pack());
            self.rcl.write(
                &StoreTileBufferGeneral {
                    buffer_to_store: 8,
                    ..StoreTileBufferGeneral::default()
                }
                .pack(),
            );
            if first {
                self.rcl.write(&ClearRenderTargets::default().pack());
            }
            self.rcl.write(&EndOfTileMarker::default().pack());
        }
        self.rcl.write(&FlushVcdCache::default().pack());
    }

    fn transfer(&mut self, s: Surface, slot: u32, delta: u32, load: bool, resolve: bool) {
        let bo = self.buffers.iter().find(|b| b.external == s.bo).unwrap();
        let address = bo.offset + s.offset + delta;
        let (memory_format, height_in_ub_or_stride) = match s.tiling {
            1 => (4, s.padded_height_ub),
            2 => (5, s.padded_height_ub),
            _ => (0, s.stride),
        };
        let r_b_swap = matches!(s.format, 0 | 17 | 20 | 26);
        let decimate_mode = if resolve {
            1
        } else if self.state.msaa {
            3
        } else {
            0
        };
        if load {
            self.indirect.write(
                &LoadTileBufferGeneral {
                    buffer_to_load: slot,
                    address,
                    memory_format,
                    height_in_ub_or_stride,
                    r_b_swap,
                    decimate_mode,
                    input_image_format: clear::image(s.format),
                    ..LoadTileBufferGeneral::default()
                }
                .pack(),
            );
        } else {
            self.indirect.write(
                &StoreTileBufferGeneral {
                    buffer_to_store: slot,
                    address,
                    memory_format,
                    height_in_ub_or_stride,
                    r_b_swap,
                    decimate_mode,
                    output_image_format: clear::image(s.format),
                    ..StoreTileBufferGeneral::default()
                }
                .pack(),
            );
        }
    }

    fn tile_list(&mut self, layer: u32, covered: bool) {
        let start = self.buffers[2].offset + self.indirect.align(32);
        self.indirect
            .write(&TileCoordinatesImplicit::default().pack());
        let mut clear = false;
        if self.state.general {
            for i in 0..self.state.nrt {
                let t = self.state.rt[i as usize];
                if !t.surf.bo.is_null() {
                    if t.load == 1 {
                        self.transfer(t.surf, i, layer * t.layer_stride, true, false);
                    } else {
                        clear = true;
                    }
                }
            }
        } else if self.state.has_color {
            clear = self.state.load != 1;
            if !clear && !covered {
                self.transfer(self.state.color, 0, 0, true, false);
            }
        }
        let mut stored = false;
        for load in [true, false] {
            for aspect in self.state.zs {
                if (if load { aspect.load } else { aspect.store }) && !aspect.surf.bo.is_null() {
                    let slot = match aspect.surf.format {
                        21 => 10,
                        6 => 11,
                        _ => 9,
                    };
                    self.transfer(aspect.surf, slot, layer * aspect.layer_stride, load, false);
                    stored |= !load;
                }
            }
            if load {
                self.indirect.write(&EndOfLoads::default().pack());
                if self.state.draw_count > 0 {
                    self.indirect.write(
                        &PrimListFormat {
                            primitive_type: 2,
                            ..PrimListFormat::default()
                        }
                        .pack(),
                    );
                    self.indirect.write(&SetInstanceid::default().pack());
                    self.indirect
                        .write(&BranchToImplicitTileList::default().pack());
                    if self.state.counted {
                        self.indirect
                            .write(&OcclusionQueryCounter::default().pack());
                    }
                }
            }
        }
        if self.state.general {
            for i in 0..self.state.nrt {
                let t = self.state.rt[i as usize];
                if t.surf.bo.is_null() {
                    continue;
                }
                if t.store {
                    self.transfer(t.surf, i, layer * t.layer_stride, false, false);
                    stored = true;
                }
                if !t.resolve.bo.is_null() {
                    self.transfer(t.resolve, i, 0, false, true);
                    stored = true;
                }
            }
        } else if self.state.has_color {
            if !self.state.copy_only {
                self.transfer(self.state.color, 0, 0, false, false);
            }
            if self.state.has_copy {
                self.transfer(self.state.copy, 0, 0, false, false);
            }
            if self.state.has_color1 {
                self.transfer(self.state.color1, 1, 0, false, false);
            }
            stored = true;
        }
        if !stored {
            self.indirect.write(
                &StoreTileBufferGeneral {
                    buffer_to_store: 8,
                    ..StoreTileBufferGeneral::default()
                }
                .pack(),
            );
        }
        let [z, s] = self.state.zs;
        if clear || z.load != s.load || (!z.load && (z.store || s.store)) {
            self.indirect.write(&ClearRenderTargets::default().pack());
        }
        self.indirect.write(&EndOfTileMarker::default().pack());
        self.indirect.write(&ReturnFromSubList::default().pack());
        self.rcl.write(
            &StartAddressOfGenericTileList {
                start,
                end: self.buffers[2].offset + self.indirect.offset as u32,
                ..StartAddressOfGenericTileList::default()
            }
            .pack(),
        );
    }

    fn coordinate(&mut self, x: u32, y: u32) {
        self.rcl.write(
            &SupertileCoordinates {
                column_number_in_supertiles: x,
                row_number_in_supertiles: y,
                ..SupertileCoordinates::default()
            }
            .pack(),
        );
    }

    pub(super) fn render(&mut self) {
        if self.state.draw_count != 0 {
            self.bcl.write(&Flush::default().pack());
        }
        self.configure();
        let grid = expected_grid(self.state.draw_tiles_x, self.state.draw_tiles_y, 255);
        self.initial_clear(grid);
        let [w, h, cols, rows] = grid;
        let mut emitted = 0;
        if self.state.tile_cover {
            // The sparse fixtures use 640x480 RGBA8 tiles. Their touch
            // rectangles select the origin and columns 2 through 4 of row 1.
            assert_eq!((self.state.tile_w * w, self.state.tile_h * h), (64, 64));
            assert_eq!((cols, rows), (10, 8));
            let touched = self.state.cover_touch[0] != 0;
            let general = self.state.general;
            self.tile_list(0, false);
            if touched || general {
                self.coordinate(0, 0);
                emitted = 1;
                if touched {
                    if !general && self.state.cover_full[0] != 0 {
                        self.layer_base(0);
                        self.tile_list(0, true);
                    }
                    for x in 2..=4 {
                        self.coordinate(x, 1);
                        emitted += 1;
                    }
                }
                if general {
                    self.state.store_bounds = if touched {
                        [0, 0, 320, 128]
                    } else {
                        [0, 0, 64, 64]
                    }
                    .into();
                }
            } else {
                // An empty compositor mask uses the 505x199 bounding box.
                for y in 0..4 {
                    for x in 0..8 {
                        self.coordinate(x, y);
                        emitted += 1;
                    }
                }
            }
        } else {
            for layer in 0..self.state.layers {
                if layer != 0 {
                    self.layer_base(layer);
                }
                self.tile_list(layer, false);
                for y in 0..rows {
                    for x in 0..cols {
                        self.coordinate(x, y);
                        emitted += 1;
                    }
                }
            }
        }
        self.rcl.write(&EndOfRendering::default().pack());
        self.state.failed |= self.bcl.failed || self.rcl.failed || self.indirect.failed;
        if !self.state.failed {
            self.state.perf_st_emit = emitted;
            self.state.perf_st_grid = rows * cols * self.state.layers;
        }
    }
}
