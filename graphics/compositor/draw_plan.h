/* Private WindowServer draw planning and 2D mf_draw assembly. */
#ifndef PECTIN_DRAW_PLAN_H
#define PECTIN_DRAW_PLAN_H
#include "storage.h"
#include "validation.h"
#include <string.h>

struct pectin_pipeline;
struct pectin_draw_inputs {
   struct pectin_stage_plan stages[2];
   bool hits[2], big_miss;
   struct pectin_reservation reservation;
};
struct pectin_draw_plan {
   uint64_t picture_key, pipeline_key;
   uint32_t vertex_bytes, param_bytes;
   bool tiled, opaque;
};
struct pectin_draw_room {
   struct pectin_usage usage;
   struct pectin_stream_buffers streams;
   uint32_t count, foreign;
   bool active, second_store, copy, cache_used, commands_fit;
};
/* Read only while the current recording is active under g_lock. The
 * pointers stay at the batch's home address across park and restore.
 * Only the first *count BO pointers are initialized. */
struct pectin_draw_job {
   struct mf_job *job;
   struct mf_bo *const *buffers;
   const uint32_t *count, *foreign;
   const bool *second_store, *copy;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct pectin_stream_buffers (*streams)(void);
#else
   const struct pectin_stream_storage *streams;
#endif
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool (*has_room)(const struct mf_job *, uint32_t bcl_bytes, uint32_t indirect_bytes);
#endif
};
enum { PECTIN_DRAW_CONTINUE, PECTIN_DRAW_QUEUE, PECTIN_DRAW_DRAIN };
struct pectin_draw_bindings {
   const struct mf_render_pipeline *pipeline;
   struct mf_bo *vertex, *params, *textures[2];
   const struct mf_surface *tiled;
   uint32_t vertex_offset, param_offset, texture_offsets[2], count, width, height;
   struct mf_rect clip;
};
struct pectin_draw_progress { uint32_t vb_used, param_used, draws, ops; };
struct pectin_sample {
   uint64_t generation;
   uint32_t handle, va, offset, pitch, width, height;
   int format;
   bool clean, cached;
};
struct pectin_pixels {
   const void *vertices, *params, *packed[2];
   struct pectin_sample sources[2];
};

const char *pectin_draw_input(struct pectin_draw_inputs *, uint32_t slot, struct pectin_surface, int op,
                              uint32_t target);
bool pectin_reserve_inputs(struct pectin_draw_inputs *);
struct pectin_draw_plan pectin_plan_draw(const struct pectin_pipeline *, const struct pectin_raster *,
                                          uint64_t textures, uint32_t blocks, bool unbounded, bool cropped,
                                          uint32_t prior_ops);
uint32_t pectin_draw_action(const struct pectin_draw_plan *, const struct pectin_draw_inputs *,
                            const struct pectin_draw_room *, const bool readers[24], struct mf_bo *const *bos);
bool pectin_record_draw(struct pectin_draw_progress *, uint32_t op, uint32_t vertices, uint32_t params);
#ifdef PECTIN_COMPOSITOR_COMPARISON
int pectin_blur_reach(const float *offsets, uint32_t taps, uint32_t width, uint32_t height);
void pectin_draw_record(struct mf_draw *, const struct pectin_draw_bindings *, const struct pectin_raster *);
uint64_t pectin_hash_draw(uint64_t initial, const struct pectin_draw_plan *, const struct mf_draw *,
                          const struct pectin_raster *, const struct pectin_pixels *,
                          uint64_t (*mix)(uint64_t, const void *, size_t));

static inline void
draw_record(struct mf_draw *out, struct pectin_draw_bindings bindings, const struct pectin_raster *raster)
{
   /* The Rust writer fills the prefix ending at write_disable. The remaining
    * fields stay zero for the V3D encoder's legacy 2D path. */
   memset(out, 0, sizeof(*out));
   pectin_draw_record(out, &bindings, raster);
}
#endif

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(pectin_draw_inputs, 56, 4);
CHECK_FIELD(pectin_draw_inputs, stages, 0);
CHECK_FIELD(pectin_draw_inputs, hits, 40);
CHECK_FIELD(pectin_draw_inputs, big_miss, 42);
CHECK_FIELD(pectin_draw_inputs, reservation, 44);
CHECK_LAYOUT(pectin_draw_plan, 32, 8);
CHECK_FIELD(pectin_draw_plan, picture_key, 0);
CHECK_FIELD(pectin_draw_plan, pipeline_key, 8);
CHECK_FIELD(pectin_draw_plan, vertex_bytes, 16);
CHECK_FIELD(pectin_draw_plan, param_bytes, 20);
CHECK_FIELD(pectin_draw_plan, tiled, 24);
CHECK_FIELD(pectin_draw_plan, opaque, 25);
CHECK_LAYOUT(pectin_draw_room, 56, 8);
CHECK_FIELD(pectin_draw_room, usage, 0);
CHECK_FIELD(pectin_draw_room, streams, 16);
CHECK_FIELD(pectin_draw_room, count, 40);
CHECK_FIELD(pectin_draw_room, foreign, 44);
CHECK_FIELD(pectin_draw_room, active, 48);
CHECK_FIELD(pectin_draw_room, second_store, 49);
CHECK_FIELD(pectin_draw_room, copy, 50);
CHECK_FIELD(pectin_draw_room, cache_used, 51);
CHECK_FIELD(pectin_draw_room, commands_fit, 52);
CHECK_FIELD(pectin_draw_job, job, 0);
CHECK_FIELD(pectin_draw_job, buffers, 8);
CHECK_FIELD(pectin_draw_job, count, 16);
CHECK_FIELD(pectin_draw_job, foreign, 24);
CHECK_FIELD(pectin_draw_job, second_store, 32);
CHECK_FIELD(pectin_draw_job, copy, 40);
CHECK_FIELD(pectin_draw_job, streams, 48);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_LAYOUT(pectin_draw_job, 64, 8);
CHECK_FIELD(pectin_draw_job, has_room, 56);
#else
CHECK_LAYOUT(pectin_draw_job, 56, 8);
#endif
CHECK_LAYOUT(pectin_draw_bindings, 96, 8);
CHECK_FIELD(pectin_draw_bindings, pipeline, 0);
CHECK_FIELD(pectin_draw_bindings, vertex, 8);
CHECK_FIELD(pectin_draw_bindings, params, 16);
CHECK_FIELD(pectin_draw_bindings, textures, 24);
CHECK_FIELD(pectin_draw_bindings, tiled, 40);
CHECK_FIELD(pectin_draw_bindings, vertex_offset, 48);
CHECK_FIELD(pectin_draw_bindings, param_offset, 52);
CHECK_FIELD(pectin_draw_bindings, texture_offsets, 56);
CHECK_FIELD(pectin_draw_bindings, count, 64);
CHECK_FIELD(pectin_draw_bindings, width, 68);
CHECK_FIELD(pectin_draw_bindings, height, 72);
CHECK_FIELD(pectin_draw_bindings, clip, 76);
CHECK_LAYOUT(pectin_draw_progress, 16, 4);
CHECK_FIELD(pectin_draw_progress, vb_used, 0);
CHECK_FIELD(pectin_draw_progress, param_used, 4);
CHECK_FIELD(pectin_draw_progress, draws, 8);
CHECK_FIELD(pectin_draw_progress, ops, 12);
CHECK_LAYOUT(pectin_sample, 40, 8);
CHECK_FIELD(pectin_sample, generation, 0);
CHECK_FIELD(pectin_sample, handle, 8);
CHECK_FIELD(pectin_sample, va, 12);
CHECK_FIELD(pectin_sample, offset, 16);
CHECK_FIELD(pectin_sample, pitch, 20);
CHECK_FIELD(pectin_sample, width, 24);
CHECK_FIELD(pectin_sample, height, 28);
CHECK_FIELD(pectin_sample, format, 32);
CHECK_FIELD(pectin_sample, clean, 36);
CHECK_FIELD(pectin_sample, cached, 37);
CHECK_LAYOUT(pectin_pixels, 112, 8);
CHECK_FIELD(pectin_pixels, vertices, 0);
CHECK_FIELD(pectin_pixels, params, 8);
CHECK_FIELD(pectin_pixels, packed, 16);
CHECK_FIELD(pectin_pixels, sources, 32);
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
