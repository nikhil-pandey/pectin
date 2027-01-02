//! V3D 7.1 fixed renderer packets from graphics/metal/renderer/pass.h at a9eb672e.
//! Draw sequence from native/fixed_draw.h at d9d81aee.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
//! Layouts follow Mesa 26.3.2 src/broadcom/cle/{v3d_packet.xml,gen_pack_header.py}.
//! Copyright (C) 2016 Intel Corporation
//! Copyright (C) 2016 Broadcom
//! SPDX-License-Identifier: MIT
//! See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

use super::Commands;
use crate::fixed_pass::{Target, Window};
use core::mem::offset_of;

// The same Mesa header supplies every initial value, including sub-IDs,
// and the packer that consumes the record. native/fixed_pass.h checks
// each field, the native record size and the encoded packet length.
macro_rules! packet {
    ($record:ident, $mesa:ident, $length:literal, $bytes:literal $(, $field:ident : $ty:ty => $offset:literal)* $(,)?) => {
        record!($record, $mesa, $bytes, opcode: u32 => 0 $(, $field: $ty => $offset)*);

        impl $record {
            fn header() -> Self {
                // SAFETY: The generated header is a fully initialized
                // immutable record in the device or workload translation unit.
                unsafe extern "C" {
                    #[link_name = concat!("pectin_header_", stringify!($mesa))]
                    safe static HEADER: $record;
                }
                HEADER
            }

            /// # Safety
            /// The current cursor must admit this complete packet.
            unsafe fn write(self, stream: &mut Commands) {
                // SAFETY: The caller owns the next packet in the mapped
                // command stream. Mesa retains neither pointer.
                unsafe {
                    self.pack(stream.cursor);
                    stream.cursor = stream.cursor.add($length);
                }
            }
        }
    };
}

macro_rules! emit {
    ($stream:expr, $record:ident $(, $field:ident : $value:expr)* $(,)?) => {
        $record { $($field: $value,)* ..$record::header() }.write($stream)
    };
}

packet!(Clip, CLIP_WINDOW, 9, 20,
    clip_window_height_in_pixels: u32 => 4,
    clip_window_width_in_pixels: u32 => 8,
    clip_window_bottom_pixel_coordinate: u32 => 12,
    clip_window_left_pixel_coordinate: u32 => 16,
);
packet!(Binning, TILE_BINNING_MODE_CFG, 9, 28,
    height_in_pixels: u32 => 4,
    width_in_pixels: u32 => 8,
    log2_tile_height: u32 => 12,
    log2_tile_width: u32 => 16,
    tile_allocation_block_size: u32 => 20,
    tile_allocation_initial_block_size: u32 => 24,
);
packet!(FlushCache, FLUSH_VCD_CACHE, 1, 4);
packet!(Occlusion, OCCLUSION_QUERY_COUNTER, 5, 8, address: u32 => 4);
packet!(Start, START_TILE_BINNING, 1, 4);
packet!(VertexCache, VCM_CACHE_SIZE, 2, 12,
    number_of_16_vertex_batches_for_rendering: u32 => 4,
    number_of_16_vertex_batches_for_binning: u32 => 8,
);
packet!(Point, POINT_SIZE, 5, 8, point_size: f32 => 4);
packet!(Line, LINE_WIDTH, 5, 8, line_width: f32 => 4);
packet!(Scale, CLIPPER_XY_SCALING, 9, 12,
    viewport_half_height_in_1_64th_of_pixel: f32 => 4,
    viewport_half_width_in_1_64th_of_pixel: f32 => 8,
);
packet!(Depth, CLIPPER_Z_SCALE_AND_OFFSET, 9, 12,
    viewport_z_offset_zc_to_zs: f32 => 4,
    viewport_z_scale_zc_to_zs: f32 => 8,
);
packet!(Planes, CLIPPER_Z_MIN_MAX_CLIPPING_PLANES, 9, 12, maximum_zw: f32 => 4, minimum_zw: f32 => 8);
packet!(Viewport, VIEWPORT_OFFSET, 9, 20,
    coarse_y: i32 => 4,
    fine_y: f32 => 8,
    coarse_x: i32 => 12,
    fine_x: f32 => 16,
);
packet!(Implicit, TILE_COORDINATES_IMPLICIT, 1, 4);
packet!(Load, LOAD_TILE_BUFFER_GENERAL, 13, 40,
    address: u32 => 4,
    height: u32 => 8,
    height_in_ub_or_stride: u32 => 12,
    r_b_swap: bool => 16,
    channel_reverse: bool => 17,
    force_alpha_1: bool => 18,
    input_image_format: u32 => 20,
    decimate_mode: u32 => 24,
    flip_y: bool => 28,
    memory_format: u32 => 32,
    buffer_to_load: u32 => 36,
);
packet!(EndLoads, END_OF_LOADS, 1, 4);
packet!(Primitive, PRIM_LIST_FORMAT, 2, 12, tri_strip_or_fan: bool => 4, primitive_type: u32 => 8);
packet!(Instance, SET_INSTANCEID, 5, 8, instance_id: u32 => 4);
packet!(Branch, BRANCH_TO_IMPLICIT_TILE_LIST, 2, 8, tile_list_set_number: u32 => 4);
packet!(Store, STORE_TILE_BUFFER_GENERAL, 13, 44,
    address: u32 => 4,
    height: u32 => 8,
    height_in_ub_or_stride: u32 => 12,
    r_b_swap: bool => 16,
    channel_reverse: bool => 17,
    clear_buffer_being_stored: bool => 18,
    output_image_format: u32 => 20,
    decimate_mode: u32 => 24,
    dither_mode: u32 => 28,
    flip_y: bool => 32,
    memory_format: u32 => 36,
    buffer_to_store: u32 => 40,
);
packet!(Clear, CLEAR_RENDER_TARGETS, 1, 4);
packet!(EndTile, END_OF_TILE_MARKER, 1, 4);
packet!(Return, RETURN_FROM_SUB_LIST, 1, 4);
packet!(Rendering, TILE_RENDERING_MODE_CFG_COMMON, 9, 52,
    pad: u32 => 4,
    log2_tile_height: u32 => 8,
    log2_tile_width: u32 => 12,
    early_depth_stencil_clear: bool => 16,
    internal_depth_type: u32 => 20,
    early_z_disable: bool => 24,
    early_z_test_and_update_direction: u32 => 28,
    depth_buffer_disable: bool => 32,
    double_buffer_in_non_ms_mode: bool => 33,
    multisample_mode_4x: bool => 34,
    image_height_pixels: u32 => 36,
    image_width_pixels: u32 => 40,
    number_of_render_targets: u32 => 44,
    sub_id: u32 => 48,
);
packet!(Color, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, 9, 32,
    clear_color_low_bits: u32 => 4,
    internal_type_and_clamping: u32 => 8,
    internal_bpp: u32 => 12,
    stride: u32 => 16,
    base_address: u32 => 20,
    render_target_number: u32 => 24,
    sub_id: u32 => 28,
);
packet!(DepthClear, TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, 9, 20,
    unused: u32 => 4,
    z_clear_value: f32 => 8,
    stencil_clear_value: u32 => 12,
    sub_id: u32 => 16,
);
packet!(BlockSize, TILE_LIST_INITIAL_BLOCK_SIZE, 2, 12,
    use_auto_chained_tile_lists: bool => 4,
    size_of_first_block_in_chained_tile_lists: u32 => 8,
);
packet!(TileBase, MULTICORE_RENDERING_TILE_LIST_SET_BASE, 5, 12,
    address: u32 => 4,
    tile_list_set_number: u32 => 8,
);
packet!(Coordinates, TILE_COORDINATES, 4, 12, tile_row_number: u32 => 4, tile_column_number: u32 => 8);
packet!(Supertiles, MULTICORE_RENDERING_SUPERTILE_CFG, 9, 36,
    number_of_bin_tile_lists: u32 => 4,
    supertile_raster_order: bool => 8,
    multicore_enable: bool => 9,
    total_frame_height_in_tiles: u32 => 12,
    total_frame_width_in_tiles: u32 => 16,
    total_frame_height_in_supertiles: u32 => 20,
    total_frame_width_in_supertiles: u32 => 24,
    supertile_height_in_tiles: u32 => 28,
    supertile_width_in_tiles: u32 => 32,
);
packet!(TileList, START_ADDRESS_OF_GENERIC_TILE_LIST, 9, 12, start: u32 => 4, end: u32 => 8);
packet!(Supertile, SUPERTILE_COORDINATES, 3, 12,
    row_number_in_supertiles: u32 => 4,
    column_number_in_supertiles: u32 => 8,
);
packet!(End, END_OF_RENDERING, 1, 4);
packet!(Flush, FLUSH, 1, 4);

// Constants checked against Mesa in native/fixed_pass.h.
const TILE_64: u32 = 3;
const BLOCK_128: u32 = 1;
const RASTER: u32 = 0;
const RGBA8: u32 = 27;
const COLOR_ZERO: u32 = 0;
const NONE: u32 = 8;

/// # Safety
/// Own a command stream with space for one clip window.
pub(super) unsafe fn clip(stream: &mut Commands, window: Window) {
    // SAFETY: The caller reserves the complete clip packet.
    unsafe {
        emit!(stream, Clip,
            clip_window_left_pixel_coordinate: window.x,
            clip_window_bottom_pixel_coordinate: window.y,
            clip_window_width_in_pixels: window.width,
            clip_window_height_in_pixels: window.height);
    }
}

/// # Safety
/// Supply a newly reset binning stream with space for the full prologue.
pub(super) unsafe fn begin(stream: &mut Commands, target: Target) {
    let width = target.width as u32;
    let height = target.height as u32;
    let half_width = target.width as f32 * 0.5;
    let half_height = target.height as f32 * 0.5;
    // SAFETY: This fixed sequence writes the prologue into the exclusive
    // binning mapping. The first clip covers the entire validated target.
    unsafe {
        emit!(stream, Binning,
            width_in_pixels: width,
            height_in_pixels: height,
            log2_tile_width: TILE_64,
            log2_tile_height: TILE_64,
            tile_allocation_initial_block_size: BLOCK_128,
            tile_allocation_block_size: BLOCK_128);
        emit!(stream, FlushCache);
        emit!(stream, Occlusion);
        emit!(stream, Start);
        emit!(stream, VertexCache,
            number_of_16_vertex_batches_for_binning: 4,
            number_of_16_vertex_batches_for_rendering: 4);
        emit!(stream, Point, point_size: 1.0);
        emit!(stream, Line, line_width: 1.0);
        clip(
            stream,
            target.clip(Window {
                x: 0,
                y: 0,
                width,
                height,
            }),
        );
        emit!(stream, Scale,
            viewport_half_width_in_1_64th_of_pixel: 64.0 * half_width,
            viewport_half_height_in_1_64th_of_pixel: 64.0 * -half_height);
        emit!(stream, Depth, viewport_z_scale_zc_to_zs: 1.0);
        emit!(stream, Planes, maximum_zw: 1.0);
        emit!(stream, Viewport, fine_x: half_width, fine_y: half_height);
    }
}

/// # Safety
/// The binning stream has one final byte available.
pub(super) unsafe fn flush(stream: &mut Commands) {
    // SAFETY: FLUSH consumes one byte.
    unsafe { emit!(stream, Flush) };
}

/// # Safety
/// Supply the generic sub-list region at the start of a render mapping.
pub(super) unsafe fn tile(stream: &mut Commands, target: Target, draws: bool) {
    // SAFETY: Even with a load and draws the complete list fits in the
    // reserved 256 bytes before the first rendering command.
    unsafe {
        emit!(stream, Implicit);
        if target.load {
            emit!(stream, Load,
                buffer_to_load: COLOR_ZERO,
                memory_format: RASTER,
                input_image_format: RGBA8,
                height: target.height as u32,
                height_in_ub_or_stride: target.pitch as u32,
                address: target.address);
        }
        emit!(stream, EndLoads);
        if draws {
            emit!(stream, Primitive, primitive_type: 2); // LIST_TRIANGLES
            emit!(stream, Instance);
            emit!(stream, Branch);
        }
        emit!(stream, Store,
            buffer_to_store: COLOR_ZERO,
            memory_format: RASTER,
            output_image_format: RGBA8,
            height: target.height as u32,
            height_in_ub_or_stride: target.pitch as u32,
            address: target.address);
        emit!(stream, Clear);
        emit!(stream, EndTile);
        emit!(stream, Return);
    }
}

/// # Safety
/// Own the remaining render mapping with room for the fixed prologue,
/// two priming tiles, at most 256 supertiles and an end packet.
pub(super) unsafe fn render(
    stream: &mut Commands,
    target: Target,
    base: u32,
    start: u32,
    end: u32,
) {
    let tiles = target.tiles();
    let grid = tiles.grid;
    // SAFETY: The validated raster target has one color attachment. The
    // fixed stream retains its tile sub-list through the final coordinate.
    unsafe {
        emit!(stream, Rendering,
            image_width_pixels: target.width as u32,
            image_height_pixels: target.height as u32,
            log2_tile_width: TILE_64,
            log2_tile_height: TILE_64,
            number_of_render_targets: 1,
            internal_depth_type: 0, // V3D_INTERNAL_TYPE_DEPTH_32F
            early_z_disable: !target.depth,
            depth_buffer_disable: !target.depth,
            early_z_test_and_update_direction: 0);
        emit!(stream, Color,
            internal_bpp: 0,
            stride: 32,
            internal_type_and_clamping: 8, // V3D_RENDER_TARGET_TYPE_CLAMP_8
            clear_color_low_bits: target.clear);
        emit!(stream, DepthClear, z_clear_value: 1.0);
        emit!(stream, BlockSize,
            size_of_first_block_in_chained_tile_lists: BLOCK_128,
            use_auto_chained_tile_lists: true);
        emit!(stream, TileBase, address: base);
        emit!(stream, Supertiles,
            total_frame_width_in_tiles: tiles.columns,
            total_frame_height_in_tiles: tiles.rows,
            total_frame_width_in_supertiles: grid.columns,
            total_frame_height_in_supertiles: grid.rows,
            supertile_width_in_tiles: grid.width,
            supertile_height_in_tiles: grid.height,
            number_of_bin_tile_lists: 1);
        for clear in [true, false] {
            emit!(stream, Coordinates);
            emit!(stream, EndLoads);
            emit!(stream, Store, buffer_to_store: NONE);
            if clear {
                emit!(stream, Clear);
            }
            emit!(stream, EndTile);
        }
        emit!(stream, FlushCache);
        emit!(stream, TileList, start: start, end: end);
        for row in 0..grid.rows {
            for column in 0..grid.columns {
                emit!(stream, Supertile,
                    column_number_in_supertiles: column,
                    row_number_in_supertiles: row);
            }
        }
        emit!(stream, End);
    }
}

packet!(Config, CFG_BITS, 4, 40,
    z_clipping_mode: u32 => 4,
    direct3d_provoking_vertex: bool => 8,
    direct3d_point_fill_mode: bool => 9,
    blend_enable: bool => 10,
    stencil_enable: bool => 11,
    z_updates_enable: bool => 12,
    depth_test_function: u32 => 16,
    direct3d_wireframe_triangles_mode: bool => 20,
    z_clamp_mode: bool => 21,
    rasterizer_oversample_mode: u32 => 24,
    depth_bounds_test_enable: bool => 28,
    line_rasterization: u32 => 32,
    enable_depth_offset: bool => 36,
    clockwise_primitives: bool => 37,
    enable_reverse_facing_primitive: bool => 38,
    enable_forward_facing_primitive: bool => 39,
);
packet!(BlendEnables, BLEND_ENABLES, 2, 8, mask: u32 => 4);
packet!(Blend, BLEND_CFG, 5, 32,
    render_target_mask: u32 => 4,
    color_blend_dst_factor: u32 => 8,
    color_blend_src_factor: u32 => 12,
    color_blend_mode: u32 => 16,
    alpha_blend_dst_factor: u32 => 20,
    alpha_blend_src_factor: u32 => 24,
    alpha_blend_mode: u32 => 28,
);
packet!(ShaderState, GL_SHADER_STATE, 5, 12, address: u32 => 4, number_of_attribute_arrays: u32 => 8);
packet!(IndexBuffer, INDEX_BUFFER_SETUP, 9, 12, address: u32 => 4, size: u32 => 8);
packet!(Indexed, INDEXED_PRIM_LIST, 10, 24,
    index_offset: u32 => 4,
    enable_primitive_restarts: bool => 8,
    length: u32 => 12,
    index_type: u32 => 16,
    mode: u32 => 20,
);
packet!(Vertices, VERTEX_ARRAY_PRIMS, 10, 16,
    index_of_first_vertex: u32 => 4,
    length: u32 => 8,
    mode: u32 => 12,
);

/// # Safety
/// The draw plan must have validated the complete command reservation.
/// Keep the selected vertex layout and any index buffer live through recording.
pub(super) unsafe fn draw(
    stream: &mut Commands,
    draw: &super::Draw,
    plan: crate::fixed_draw::Packets,
    state: u32,
    attributes: u8,
) {
    // The fixed pipeline always emits triangles and uses additive blending
    // with an inverse source alpha destination factor.
    const TRIANGLES: u32 = 4;
    const ADD: u32 = 0;
    const INV_SRC_ALPHA: u32 = 7;
    // SAFETY: The checked 256-byte draw budget covers every branch below.
    unsafe {
        emit!(stream, Config,
            enable_forward_facing_primitive: true,
            enable_reverse_facing_primitive: plan.reverse,
            clockwise_primitives: true,
            z_clipping_mode: 2, // V3D_Z_CLIP_MODE_ZERO_TO_ONE
            z_updates_enable: plan.write_depth,
            depth_test_function: plan.compare.into(),
            blend_enable: plan.blend);
        emit!(stream, BlendEnables, mask: plan.blend.into());
        if plan.blend {
            emit!(stream, Blend,
                render_target_mask: 1,
                alpha_blend_mode: ADD,
                color_blend_mode: ADD,
                alpha_blend_dst_factor: INV_SRC_ALPHA,
                color_blend_dst_factor: INV_SRC_ALPHA,
                alpha_blend_src_factor: 1,
                color_blend_src_factor: plan.source_factor.into());
        }
        emit!(stream, ShaderState, address: state, number_of_attribute_arrays: attributes.into());
        if plan.index_type != 0 {
            emit!(stream, IndexBuffer, address: draw.index, size: draw.index_bytes);
            emit!(stream, Indexed,
                mode: TRIANGLES,
                length: draw.count,
                index_type: plan.index_type.into());
        } else {
            emit!(stream, Vertices,
                mode: TRIANGLES,
                length: draw.count,
                index_of_first_vertex: draw.first);
        }
    }
}
