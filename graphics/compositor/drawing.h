/* Locked draw operations. The native renderer projects active fields from
 * one live draw. All callbacks are synchronous, retain no client pointers
 * and leave g_lock held. Texture metadata is disjoint from order.h storage.
 * Inline wrappers and mappings stay live until the job retires. */
#ifndef PECTIN_DRAWING_H
#define PECTIN_DRAWING_H
#include "order.h"

struct pectin_texture_fields {
   struct pectin_surface surface;
   struct pectin_source source;
};
struct pectin_client_texture {
   struct pectin_client client;
   uint32_t offset, pitch, alpha_offset, alpha_pitch;
};
struct pectin_prepared {
   struct pectin_draw_inputs inputs;
   struct pectin_source sources[2];
};
struct pectin_bound {
   struct mf_bo *buffers[2];
   uint32_t offsets[2], pitch[2], alpha_offset[2], alpha_pitch[2];
   struct pectin_sample samples[2];
};
struct pectin_texture_ops {
   const struct pectin_order *order;
   struct pectin_foreign *foreign;
   const struct pectin_history *synced;
   struct pectin_snapshot *uploads, *cache;
   struct pectin_upload_pool *pool;
   struct pectin_texture_fields (*fields)(const void *, uint32_t slot, int format);
   struct pectin_client_texture (*texture)(const void *, uint32_t slot);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool (*matches)(const void *, uint32_t slot, int format, struct pectin_binding);
#else
   struct pectin_upload_data (*upload)(const void *, uint32_t slot, int format);
#endif
   const struct pectin_upload_ops *allocator;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool (*copy)(const void *, uint32_t slot, int format, struct pectin_binding, bool cache);
   bool (*held_matches)(const void *);
   bool (*begin)(const void *);
   void (*wait)(int slot);
#endif
};
struct pectin_binding_status { const char *reason; bool ready; };
struct blur_region { uint32_t x, y, w, h, size; };
struct pectin_blur_copy { uint32_t offset; bool ready, allocate; };
struct pectin_draw_result { int status; uint64_t sequence; };

/* The draw stays live until submission returns. Project only the active
 * fields. After validation, prepare copies the stages into the frame and
 * returns the full target key. No callback retains a borrowed pointer. */
struct pectin_draw_ops {
   bool (*initialize)(uint32_t conn);
   struct pectin_stage_fields (*fields)(const struct mfws_draw *);
   struct pectin_texture_format (*texture)(const void *, uint32_t);
   struct pectin_destination (*destination)(const struct mfws_draw *, const struct stage_draw *);
   struct pectin_target_key (*prepare)(void *frame, const struct stage_draw *);
   const struct pectin_render_ops *render;
   void (*log)(uint32_t number, const char *reason, const struct mfws_draw *);
};

/* Supply normalized stages, two initialized read references, and disjoint
 * zeroed output records. Binding may replace the current job, invalidating
 * the previous room, buffer list and per-job upload snapshots. */
const char *pectin_prepare_textures(const struct pectin_texture_ops *, const void *, const struct stage_draw *,
                                    uint32_t target, struct pectin_prepared *);
struct pectin_binding_status pectin_bind_textures(const struct pectin_texture_ops *, const void *,
   const struct stage_draw *, uint32_t target, const struct mfws_ref reads[2], const struct pectin_prepared *,
   const struct pectin_draw_plan *, const struct pectin_draw_room *, struct mf_bo *const *, struct pectin_bound *);
struct pectin_blur_copy pectin_prepare_blur(const struct pectin_texture_ops *, const struct pectin_bound *,
                                            struct blur_region, uint32_t capacity);
struct pectin_draw_result pectin_submit_draw(const struct pectin_draw_ops *, uint32_t conn,
                                             const struct mfws_draw *, void *frame, bool alone);

_Static_assert(MFWS_OPEN == -1, "open drawing status");
#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(pectin_draw_ops, 56, 8);
CHECK_FIELD(pectin_draw_ops, initialize, 0);
CHECK_FIELD(pectin_draw_ops, fields, 8);
CHECK_FIELD(pectin_draw_ops, texture, 16);
CHECK_FIELD(pectin_draw_ops, destination, 24);
CHECK_FIELD(pectin_draw_ops, prepare, 32);
CHECK_FIELD(pectin_draw_ops, render, 40);
CHECK_FIELD(pectin_draw_ops, log, 48);
CHECK_LAYOUT(pectin_texture_fields, 136, 8);
CHECK_FIELD(pectin_texture_fields, surface, 0);
CHECK_FIELD(pectin_texture_fields, source, 88);
CHECK_LAYOUT(pectin_client_texture, 48, 8);
CHECK_FIELD(pectin_client_texture, client, 0);
CHECK_FIELD(pectin_client_texture, offset, 32);
CHECK_FIELD(pectin_client_texture, pitch, 36);
CHECK_FIELD(pectin_client_texture, alpha_offset, 40);
CHECK_FIELD(pectin_client_texture, alpha_pitch, 44);
CHECK_LAYOUT(pectin_prepared, 152, 8);
CHECK_FIELD(pectin_prepared, inputs, 0);
CHECK_FIELD(pectin_prepared, sources, 56);
CHECK_LAYOUT(pectin_bound, 128, 8);
CHECK_FIELD(pectin_bound, buffers, 0);
CHECK_FIELD(pectin_bound, offsets, 16);
CHECK_FIELD(pectin_bound, pitch, 24);
CHECK_FIELD(pectin_bound, alpha_offset, 32);
CHECK_FIELD(pectin_bound, alpha_pitch, 40);
CHECK_FIELD(pectin_bound, samples, 48);
CHECK_FIELD(pectin_texture_ops, order, 0);
CHECK_FIELD(pectin_texture_ops, foreign, 8);
CHECK_FIELD(pectin_texture_ops, synced, 16);
CHECK_FIELD(pectin_texture_ops, uploads, 24);
CHECK_FIELD(pectin_texture_ops, cache, 32);
CHECK_FIELD(pectin_texture_ops, pool, 40);
CHECK_FIELD(pectin_texture_ops, fields, 48);
CHECK_FIELD(pectin_texture_ops, texture, 56);
CHECK_FIELD(pectin_texture_ops, allocator, 72);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_FIELD(pectin_texture_ops, matches, 64);
CHECK_FIELD(pectin_texture_ops, copy, 80);
CHECK_FIELD(pectin_texture_ops, held_matches, 88);
CHECK_FIELD(pectin_texture_ops, begin, 96);
CHECK_LAYOUT(pectin_texture_ops, 112, 8);
CHECK_FIELD(pectin_texture_ops, wait, 104);
#else
/* The production renderer lends the validated draw's first field to the pool. */
_Static_assert(offsetof(struct mfws_draw, dst) == 0, "draw destination");
CHECK_LAYOUT(pectin_texture_ops, 80, 8);
CHECK_FIELD(pectin_texture_ops, upload, 64);
#endif
CHECK_LAYOUT(pectin_binding_status, 16, 8);
CHECK_FIELD(pectin_binding_status, reason, 0);
CHECK_FIELD(pectin_binding_status, ready, 8);
CHECK_LAYOUT(pectin_blur_copy, 8, 4);
CHECK_FIELD(pectin_blur_copy, offset, 0);
CHECK_FIELD(pectin_blur_copy, ready, 4);
CHECK_FIELD(pectin_blur_copy, allocate, 5);
CHECK_LAYOUT(pectin_draw_result, 16, 8);
CHECK_FIELD(pectin_draw_result, status, 0);
CHECK_FIELD(pectin_draw_result, sequence, 8);
#undef CHECK_LAYOUT
#undef CHECK_FIELD
#endif
