#pragma once
#include "../../../graphics/metal/renderer/inputs.h"
#include "../../../graphics/metal/renderer/context.h"
#include "../../../graphics/metal/renderer/programs.h"
#include "../../../graphics/metal/renderer/packets.h"

// Draws use two fixed vertex layouts shared by the Metal entry points.
// Keep offsets coupled to the types that actually populate the buffers.
typedef struct {
    uint8_t stride, count, offset[4], components[4];
} PectinVertexLayout;

typedef struct {
    const uint32_t *constants;
    uint32_t storage[3];
} PectinBindings;

typedef struct {
    int pipe;
    const PectinVertexLayout *layout;
    uint32_t vertex, limit, first, count;
    uint32_t index, index_bytes, index_width;  // 0 for an array draw, 2 or 4 for indices
    PectinBindings bindings;
    bool cull, depth, write_depth;
    int blend;  // 0 opaque, 1 premultiplied, 2 straight
} PectinDraw;

#include "fixed_compute.h"

extern const PectinVertexLayout pectin_quad, pectin_mesh;

typedef struct {
    uint32_t start, address;
    bool valid;
} PectinFixedAllocation;

typedef struct {
    uint64_t size;
    uint32_t base, used;
} PectinFixedStream;

_Static_assert(sizeof(PectinQuadVertex) == 32 && offsetof(PectinQuadVertex, x) == 0 &&
               offsetof(PectinQuadVertex, u) == 8 && offsetof(PectinQuadVertex, r) == 16,
               "Quad attribute offsets");
_Static_assert(sizeof(PectinMeshVertex) == 48 && offsetof(PectinMeshVertex, px) == 0 &&
               offsetof(PectinMeshVertex, nx) == 12 && offsetof(PectinMeshVertex, r) == 24 &&
               offsetof(PectinMeshVertex, u) == 40, "Mesh attribute offsets");
_Static_assert(V3D71_GL_SHADER_STATE_RECORD_length == 32 && V3D71_GL_SHADER_STATE_ATTRIBUTE_RECORD_length == 16,
               "Fixed shader and attribute records");
_Static_assert(V3D_COMPARE_FUNC_LESS == 1 && V3D_COMPARE_FUNC_ALWAYS == 7 &&
               V3D_BLEND_FACTOR_ONE == 1 && V3D_BLEND_FACTOR_SRC_ALPHA == 6 &&
               INDEX_TYPE_16_BIT == 1 && INDEX_TYPE_32_BIT == 2, "Fixed draw packet fields");
_Static_assert(PECTIN_VIEWPORT_X_SCALE == 2 && PECTIN_VIEWPORT_Y_SCALE == 3 &&
               PECTIN_VIEWPORT_Z_OFFSET == 4 && PECTIN_VIEWPORT_Z_SCALE == 5 &&
               PECTIN_TMU_CONFIG_P0 == 6 && PECTIN_TMU_CONFIG_P1 == 7 && PECTIN_SSBO_OFFSET == 19 &&
               PECTIN_WORK_GROUP_BASE == 29 && PECTIN_INLINE_UBO == 37, "Fixed program binding IDs");

_Static_assert(sizeof(PectinVertexLayout) == 10 && _Alignof(PectinVertexLayout) == 1 &&
               offsetof(PectinVertexLayout, stride) == 0 && offsetof(PectinVertexLayout, count) == 1 &&
               offsetof(PectinVertexLayout, offset) == 2 && offsetof(PectinVertexLayout, components) == 6,
               "Fixed vertex layout");
_Static_assert(sizeof(PectinFixedAllocation) == 12 && _Alignof(PectinFixedAllocation) == 4 &&
               offsetof(PectinFixedAllocation, start) == 0 && offsetof(PectinFixedAllocation, address) == 4 &&
               offsetof(PectinFixedAllocation, valid) == 8, "Indirect allocation");
_Static_assert(sizeof(PectinFixedStream) == 16 && _Alignof(PectinFixedStream) == 8 &&
               offsetof(PectinFixedStream, size) == 0 && offsetof(PectinFixedStream, base) == 8 &&
               offsetof(PectinFixedStream, used) == 12, "Indirect stream");
_Static_assert(sizeof(PectinUniform) == 8 && _Alignof(PectinUniform) == 4 &&
               offsetof(PectinUniform, kind) == 0 && offsetof(PectinUniform, value) == 4, "Fixed uniform");
_Static_assert(V3D_PRIM_TRIANGLES == 4 && ATTRIBUTE_FLOAT == 2 && V3D_Z_CLIP_MODE_ZERO_TO_ONE == 2 &&
               V3D_BLEND_MODE_ADD == 0 && V3D_BLEND_FACTOR_INV_SRC_ALPHA == 7, "Fixed draw encodings");
_Static_assert(PECTIN_PIPELINE_COUNT == 9 && sizeof(pectin_pipelines) / sizeof(*pectin_pipelines) == 9,
               "Fixed pipeline table");
const PectinPipeline *const pectin_fixed_pipelines = pectin_pipelines;

int pectin_draw(PectinRenderer *, PectinDraw);

PECTIN_PACKER(GL_SHADER_STATE_RECORD, 32, 92);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, point_size_in_shaded_vertex_data, 0, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, enable_clipping, 1, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_id_read_by_coordinate_shader, 2, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, instance_id_read_by_coordinate_shader, 3, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, base_instance_id_read_by_coordinate_shader, 4, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_id_read_by_vertex_shader, 5, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, instance_id_read_by_vertex_shader, 6, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, base_instance_id_read_by_vertex_shader, 7, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, fragment_shader_does_z_writes, 8, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, turn_off_early_z_test, 9, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2, 10, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, enable_sample_rate_shading, 11, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, any_shader_reads_hardware_written_primitive_id, 12, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, insert_primitive_id_as_first_varying_to_fragment_shader, 13, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, turn_off_scoreboard, 14, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, do_scoreboard_wait_on_first_thread_switch, 15, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, disable_implicit_point_line_varyings, 16, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, no_prim_pack, 17, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, never_defer_fep_depth_writes, 18, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, number_of_varyings_in_fragment_shader, 20, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, coordinate_shader_output_vpm_segment_size, 24, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size, 28, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, coordinate_shader_input_vpm_segment_size, 32, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, min_coord_shader_input_segments_required_in_play, 36, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_shader_output_vpm_segment_size, 40, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size, 44, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_shader_input_vpm_segment_size, 48, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, min_vertex_shader_input_segments_required_in_play, 52, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, fragment_shader_code_address, 56, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, fragment_shader_4_way_threadable, 60, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, fragment_shader_start_in_final_thread_section, 61, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, fragment_shader_propagate_nans, 62, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, fragment_shader_uniforms_address, 64, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_shader_code_address, 68, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_shader_4_way_threadable, 72, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_shader_start_in_final_thread_section, 73, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_shader_propagate_nans, 74, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, vertex_shader_uniforms_address, 76, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, coordinate_shader_code_address, 80, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, coordinate_shader_4_way_threadable, 84, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, coordinate_shader_start_in_final_thread_section, 85, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, coordinate_shader_propagate_nans, 86, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD, coordinate_shader_uniforms_address, 88, 4);
PECTIN_PACKER(GL_SHADER_STATE_RECORD_DRAW_INDEX, 32, 96);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, point_size_in_shaded_vertex_data, 0, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, enable_clipping, 1, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_id_read_by_coordinate_shader, 2, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, instance_id_read_by_coordinate_shader, 3, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, base_instance_id_read_by_coordinate_shader, 4, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, cs_basevertex, 5, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, cs_drawindex, 6, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_id_read_by_vertex_shader, 7, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, instance_id_read_by_vertex_shader, 8, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, base_instance_id_read_by_vertex_shader, 9, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vs_basevertex, 10, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vs_drawindex, 11, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, fragment_shader_does_z_writes, 12, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, turn_off_early_z_test, 13, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2, 14, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, enable_sample_rate_shading, 15, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, any_shader_reads_hardware_written_primitive_id, 16, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, insert_primitive_id_as_first_varying_to_fragment_shader, 17, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, turn_off_scoreboard, 18, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, do_scoreboard_wait_on_first_thread_switch, 19, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, disable_implicit_point_line_varyings, 20, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, no_prim_pack, 21, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, never_defer_fep_depth_writes, 22, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, number_of_varyings_in_fragment_shader, 24, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, coordinate_shader_output_vpm_segment_size, 28, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size, 32, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, coordinate_shader_input_vpm_segment_size, 36, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, min_coord_shader_input_segments_required_in_play, 40, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_shader_output_vpm_segment_size, 44, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size, 48, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_shader_input_vpm_segment_size, 52, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, min_vertex_shader_input_segments_required_in_play, 56, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, fragment_shader_code_address, 60, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, fragment_shader_4_way_threadable, 64, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, fragment_shader_start_in_final_thread_section, 65, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, fragment_shader_propagate_nans, 66, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, fragment_shader_uniforms_address, 68, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_shader_code_address, 72, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_shader_4_way_threadable, 76, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_shader_start_in_final_thread_section, 77, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_shader_propagate_nans, 78, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, vertex_shader_uniforms_address, 80, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, coordinate_shader_code_address, 84, 4);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, coordinate_shader_4_way_threadable, 88, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, coordinate_shader_start_in_final_thread_section, 89, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, coordinate_shader_propagate_nans, 90, 1);
PECTIN_MEMBER(GL_SHADER_STATE_RECORD_DRAW_INDEX, coordinate_shader_uniforms_address, 92, 4);
PECTIN_PACKER(GL_SHADER_STATE_ATTRIBUTE_RECORD, 16, 36);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, address, 0, 4);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, vec_size, 4, 4);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, type, 8, 4);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, signed_int_type, 12, 1);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, normalized_int_type, 13, 1);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, read_as_int_uint, 14, 1);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, number_of_values_read_by_coordinate_shader, 16, 4);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, number_of_values_read_by_vertex_shader, 20, 4);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, instance_divisor, 24, 4);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, stride, 28, 4);
PECTIN_MEMBER(GL_SHADER_STATE_ATTRIBUTE_RECORD, maximum_index, 32, 4);

PECTIN_COMMAND(CFG_BITS, 4, 40);
PECTIN_MEMBER(CFG_BITS, z_clipping_mode, 4, 4);
PECTIN_MEMBER(CFG_BITS, direct3d_provoking_vertex, 8, 1);
PECTIN_MEMBER(CFG_BITS, direct3d_point_fill_mode, 9, 1);
PECTIN_MEMBER(CFG_BITS, blend_enable, 10, 1);
PECTIN_MEMBER(CFG_BITS, stencil_enable, 11, 1);
PECTIN_MEMBER(CFG_BITS, z_updates_enable, 12, 1);
PECTIN_MEMBER(CFG_BITS, depth_test_function, 16, 4);
PECTIN_MEMBER(CFG_BITS, direct3d_wireframe_triangles_mode, 20, 1);
PECTIN_MEMBER(CFG_BITS, z_clamp_mode, 21, 1);
PECTIN_MEMBER(CFG_BITS, rasterizer_oversample_mode, 24, 4);
PECTIN_MEMBER(CFG_BITS, depth_bounds_test_enable, 28, 1);
PECTIN_MEMBER(CFG_BITS, line_rasterization, 32, 4);
PECTIN_MEMBER(CFG_BITS, enable_depth_offset, 36, 1);
PECTIN_MEMBER(CFG_BITS, clockwise_primitives, 37, 1);
PECTIN_MEMBER(CFG_BITS, enable_reverse_facing_primitive, 38, 1);
PECTIN_MEMBER(CFG_BITS, enable_forward_facing_primitive, 39, 1);
PECTIN_COMMAND(BLEND_ENABLES, 2, 8);
PECTIN_MEMBER(BLEND_ENABLES, mask, 4, 4);
PECTIN_COMMAND(BLEND_CFG, 5, 32);
PECTIN_MEMBER(BLEND_CFG, render_target_mask, 4, 4);
PECTIN_MEMBER(BLEND_CFG, color_blend_dst_factor, 8, 4);
PECTIN_MEMBER(BLEND_CFG, color_blend_src_factor, 12, 4);
PECTIN_MEMBER(BLEND_CFG, color_blend_mode, 16, 4);
PECTIN_MEMBER(BLEND_CFG, alpha_blend_dst_factor, 20, 4);
PECTIN_MEMBER(BLEND_CFG, alpha_blend_src_factor, 24, 4);
PECTIN_MEMBER(BLEND_CFG, alpha_blend_mode, 28, 4);
PECTIN_COMMAND(GL_SHADER_STATE, 5, 12);
PECTIN_MEMBER(GL_SHADER_STATE, address, 4, 4);
PECTIN_MEMBER(GL_SHADER_STATE, number_of_attribute_arrays, 8, 4);
PECTIN_COMMAND(INDEX_BUFFER_SETUP, 9, 12);
PECTIN_MEMBER(INDEX_BUFFER_SETUP, address, 4, 4);
PECTIN_MEMBER(INDEX_BUFFER_SETUP, size, 8, 4);
PECTIN_COMMAND(INDEXED_PRIM_LIST, 10, 24);
PECTIN_MEMBER(INDEXED_PRIM_LIST, index_offset, 4, 4);
PECTIN_MEMBER(INDEXED_PRIM_LIST, enable_primitive_restarts, 8, 1);
PECTIN_MEMBER(INDEXED_PRIM_LIST, length, 12, 4);
PECTIN_MEMBER(INDEXED_PRIM_LIST, index_type, 16, 4);
PECTIN_MEMBER(INDEXED_PRIM_LIST, mode, 20, 4);
PECTIN_COMMAND(VERTEX_ARRAY_PRIMS, 10, 16);
PECTIN_MEMBER(VERTEX_ARRAY_PRIMS, index_of_first_vertex, 4, 4);
PECTIN_MEMBER(VERTEX_ARRAY_PRIMS, length, 8, 4);
PECTIN_MEMBER(VERTEX_ARRAY_PRIMS, mode, 12, 4);
