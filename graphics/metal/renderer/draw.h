#pragma once
#include "inputs.h"
#include "context.h"
#include "programs.h"
#include "packets.h"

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

#include "../../../crates/graphics-metal/native/fixed_draw.h"
#include "../../../crates/graphics-metal/native/fixed_compute.h"

static inline bool pectin_shader_state(PectinRenderer *ctx, const PectinDraw *draw, uint32_t *gpu) {
    const PectinPipeline *p = &pectin_pipelines[draw->pipe];
    const PectinProgram *cs = &p->coordinate, *vs = &p->vertex, *fs = &p->fragment;
    PectinFixedStream stream = pectin_fixed_stream(ctx);
    const PectinFixedRange ranges[3] = {
        pectin_fixed_range(cs), pectin_fixed_range(vs), pectin_fixed_range(fs)
    };
    const PectinFixedState statePlan = pectin_metal_fixed_state(
        &stream, pectin_fixed_bindings(ctx, &draw->bindings), &ranges, draw->layout, draw->vertex);
    ctx->pass.indirect_bytes = stream.used;
    if (!statePlan.record.valid) return false;
    *gpu = statePlan.record.address;
    uint8_t *out = ctx->indirect.cpu + statePlan.record.start;
    const uint32_t coord = statePlan.uniforms[0], vertex = statePlan.uniforms[1], fragment = statePlan.uniforms[2];
    // On 7.1.10 the old implicit-varying bit inserts a primitive ID,
    // shifting each interpolated color and texture coordinate by one.
    _Static_assert(V3D71_GL_SHADER_STATE_RECORD_length == V3D71_GL_SHADER_STATE_RECORD_DRAW_INDEX_length,
                   "attribute record offset");
#define PECTIN_ENCODE_STATE(type) do { \
    const struct type state = { \
        .enable_clipping = true, \
        .fragment_shader_code_address = ctx->programs.gpuVa + fs->byte_offset, \
        .fragment_shader_uniforms_address = fragment, \
        .fragment_shader_4_way_threadable = fs->threads == 4, \
        .fragment_shader_start_in_final_thread_section = !!fs->single_seg, \
        .number_of_varyings_in_fragment_shader = fs->num_inputs, \
        .disable_implicit_point_line_varyings = !fs->impl_pl, \
        .do_scoreboard_wait_on_first_thread_switch = !!fs->lock_sb, \
        .fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2 = !!fs->uses_center_w, \
        .turn_off_early_z_test = !!fs->disable_ez, \
        .fragment_shader_does_z_writes = !!fs->writes_z, \
        .coordinate_shader_code_address = ctx->programs.gpuVa + cs->byte_offset, \
        .coordinate_shader_uniforms_address = coord, \
        .coordinate_shader_4_way_threadable = cs->threads == 4, \
        .coordinate_shader_start_in_final_thread_section = !!cs->single_seg, \
        .coordinate_shader_input_vpm_segment_size = cs->vpm_in, \
        .coordinate_shader_output_vpm_segment_size = cs->vpm_out, \
        .min_coord_shader_input_segments_required_in_play = cs->As, \
        .min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size = cs->Ve, \
        .vertex_shader_code_address = ctx->programs.gpuVa + vs->byte_offset, \
        .vertex_shader_uniforms_address = vertex, \
        .vertex_shader_4_way_threadable = vs->threads == 4, \
        .vertex_shader_start_in_final_thread_section = !!vs->single_seg, \
        .vertex_shader_input_vpm_segment_size = vs->vpm_in, \
        .vertex_shader_output_vpm_segment_size = vs->vpm_out, \
        .min_vertex_shader_input_segments_required_in_play = vs->As, \
        .min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size = vs->Ve, \
    }; \
    type##_pack(NULL, out, &state); \
} while (0)
    if (ctx->draw_index_record)
        PECTIN_ENCODE_STATE(V3D71_GL_SHADER_STATE_RECORD_DRAW_INDEX);
    else
        PECTIN_ENCODE_STATE(V3D71_GL_SHADER_STATE_RECORD);
#undef PECTIN_ENCODE_STATE
    pectin_fixed_attributes(out + V3D71_GL_SHADER_STATE_RECORD_length, draw, p, &statePlan);
    return true;
}
