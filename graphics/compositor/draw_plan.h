/* Private WindowServer draw planning and 2D mf_draw assembly. */
#ifndef PECTIN_DRAW_PLAN_H
#define PECTIN_DRAW_PLAN_H
#include "storage.h"

/* Read only while the current recording is active under g_lock. The
 * pointers stay at the batch's home address across park and restore.
 * Only the first *count BO pointers are initialized. */
struct pectin_draw_job {
   struct mf_job *job;
   struct mf_bo *const *buffers;
   const uint32_t *count, *foreign;
   const bool *second_store, *copy;
   const struct pectin_stream_storage *streams;
};
struct pectin_draw_progress { uint32_t vb_used, param_used, draws, ops; };

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_FIELD(pectin_draw_job, job, 0);
CHECK_FIELD(pectin_draw_job, buffers, 8);
CHECK_FIELD(pectin_draw_job, count, 16);
CHECK_FIELD(pectin_draw_job, foreign, 24);
CHECK_FIELD(pectin_draw_job, second_store, 32);
CHECK_FIELD(pectin_draw_job, copy, 40);
CHECK_FIELD(pectin_draw_job, streams, 48);
CHECK_LAYOUT(pectin_draw_job, 56, 8);
CHECK_LAYOUT(pectin_draw_progress, 16, 4);
CHECK_FIELD(pectin_draw_progress, vb_used, 0);
CHECK_FIELD(pectin_draw_progress, param_used, 4);
CHECK_FIELD(pectin_draw_progress, draws, 8);
CHECK_FIELD(pectin_draw_progress, ops, 12);
_Static_assert(offsetof(struct mf_draw, depth_enable) == 1008 && _Alignof(struct mf_draw) == 8, "draw prefix");
CHECK_FIELD(mf_draw, pipeline, 0);
CHECK_FIELD(mf_draw, vb.bo, 8);
CHECK_FIELD(mf_draw, vb.offset, 16);
CHECK_FIELD(mf_draw, vb.stride, 20);
CHECK_FIELD(mf_draw, attr_offsets, 24);
CHECK_FIELD(mf_draw, first_vertex, 88);
CHECK_FIELD(mf_draw, vertex_count, 92);
CHECK_FIELD(mf_draw, ubo_bo, 96);
CHECK_FIELD(mf_draw, ubo_offset, 160);
CHECK_FIELD(mf_draw, textures[0].surface, 192);
CHECK_FIELD(mf_draw, textures[0].linear_filter, 200);
CHECK_FIELD(mf_draw, textures[0].clamp_to_edge, 201);
CHECK_FIELD(mf_draw, textures[0].sampler_explicit, 202);
CHECK_FIELD(mf_draw, num_textures, 960);
CHECK_FIELD(mf_draw, vp_x, 964);
CHECK_FIELD(mf_draw, has_scissor, 980);
CHECK_FIELD(mf_draw, sc_x0, 984);
CHECK_FIELD(mf_draw, blend_custom, 1000);
CHECK_FIELD(mf_draw, blend_src_rgb, 1001);
CHECK_FIELD(mf_draw, write_disable, 1007);
#undef CHECK_FIELD
#undef CHECK_LAYOUT
#endif
