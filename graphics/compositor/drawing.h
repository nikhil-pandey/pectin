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
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct pectin_texture_fields (*fields)(const void *, uint32_t slot, int format);
   struct pectin_client_texture (*texture)(const void *, uint32_t slot);
   bool (*matches)(const void *, uint32_t slot, int format, struct pectin_binding);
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

/* Enter unlocked. The draw stays live until submission returns. Only the
 * comparison copies its normalized stages into a separate native frame.
 * No callback retains a borrowed pointer. */
struct pectin_draw_ops {
   const struct pectin_setup *setup;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct pectin_target_key (*prepare)(void *frame, const struct stage_draw *);
#endif
   const struct pectin_render_ops *render;
   void (*log)(uint32_t number, const char *reason, const struct mfws_draw *);
   const struct pectin_session *session;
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
/* A standalone draw lends an exclusive sequence output. Ordinary draws pass NULL. */
int pectin_submit_draw(const struct pectin_draw_ops *, uint32_t conn, const struct mfws_draw *,
#ifdef PECTIN_COMPOSITOR_COMPARISON
                       void *frame,
#endif
                       uint64_t *sequence);

_Static_assert(MFWS_OPEN == -1, "open drawing status");
#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
/* Rust reads selected fields only. Both the original public descriptor and
 * the fixture's draw must match the records in drawing_ffi/client.rs. */
CHECK_LAYOUT(mfws_surface, 184, 8);
CHECK_FIELD(mfws_surface, handle, 0);
CHECK_FIELD(mfws_surface, surface_id, 4);
CHECK_FIELD(mfws_surface, va, 8);
CHECK_FIELD(mfws_surface, bo_offset, 12);
CHECK_FIELD(mfws_surface, width, 16);
CHECK_FIELD(mfws_surface, height, 20);
CHECK_FIELD(mfws_surface, pitch, 24);
CHECK_FIELD(mfws_surface, len, 28);
CHECK_FIELD(mfws_surface, bpp, 32);
CHECK_FIELD(mfws_surface, fmt, 36);
CHECK_FIELD(mfws_surface, normalized, 40);
CHECK_FIELD(mfws_surface, linear, 44);
CHECK_FIELD(mfws_surface, next_width, 48);
CHECK_FIELD(mfws_surface, next_height, 52);
CHECK_FIELD(mfws_surface, next_pitch, 56);
CHECK_FIELD(mfws_surface, next_offset, 60);
CHECK_FIELD(mfws_surface, next_mix, 64);
CHECK_FIELD(mfws_surface, cpu, 72);
CHECK_FIELD(mfws_surface, alpha_off, 80);
CHECK_FIELD(mfws_surface, alpha_pitch, 84);
CHECK_FIELD(mfws_surface, alpha_cpu, 88);
CHECK_FIELD(mfws_surface, c_width, 96);
CHECK_FIELD(mfws_surface, c_height, 100);
CHECK_FIELD(mfws_surface, ycc, 104);
CHECK_FIELD(mfws_surface, cprog, 152);
CHECK_FIELD(mfws_surface, cparams, 160);
CHECK_FIELD(mfws_surface, cclamp, 168);
CHECK_FIELD(mfws_surface, gpu_clean, 169);
CHECK_FIELD(mfws_surface, no_post_sync, 170);
CHECK_FIELD(mfws_surface, gen, 176);
CHECK_LAYOUT(mfws_draw, 1344, 8);
CHECK_FIELD(mfws_draw, dst, 0);
CHECK_FIELD(mfws_draw, fs, 184);
CHECK_FIELD(mfws_draw, op, 188);
CHECK_FIELD(mfws_draw, in, 192);
CHECK_FIELD(mfws_draw, tex, 200);
CHECK_FIELD(mfws_draw, blend, 568);
CHECK_FIELD(mfws_draw, blend_state, 572);
CHECK_FIELD(mfws_draw, st, 580);
CHECK_FIELD(mfws_draw, glass, 676);
CHECK_FIELD(mfws_draw, glass_ok, 688);
CHECK_FIELD(mfws_draw, glass_cm, 692);
CHECK_FIELD(mfws_draw, glass_op, 740);
CHECK_FIELD(mfws_draw, glass_mlc, 744);
CHECK_FIELD(mfws_draw, glass_cm_ok, 748);
CHECK_FIELD(mfws_draw, texfn, 752);
CHECK_FIELD(mfws_draw, tf, 756);
CHECK_FIELD(mfws_draw, vcm_ok, 804);
CHECK_FIELD(mfws_draw, vcm, 808);
CHECK_FIELD(mfws_draw, vcm_p, 888);
CHECK_FIELD(mfws_draw, bvcm_ok, 896);
CHECK_FIELD(mfws_draw, bvcm, 900);
CHECK_FIELD(mfws_draw, bvcm_p, 980);
CHECK_FIELD(mfws_draw, blur_off, 988);
CHECK_FIELD(mfws_draw, blur_w, 1052);
CHECK_FIELD(mfws_draw, blur_edr, 1084);
CHECK_FIELD(mfws_draw, blur_taps, 1088);
CHECK_FIELD(mfws_draw, blur_div_a, 1092);
CHECK_FIELD(mfws_draw, blur_sym, 1096);
CHECK_FIELD(mfws_draw, vb, 1100);
CHECK_FIELD(mfws_draw, vb_edr, 1156);
CHECK_FIELD(mfws_draw, hk, 1160);
CHECK_FIELD(mfws_draw, sdf_k, 1272);
CHECK_FIELD(mfws_draw, copy_rc, 1276);
CHECK_FIELD(mfws_draw, copy_edge, 1292);
CHECK_FIELD(mfws_draw, write_mask, 1296);
CHECK_FIELD(mfws_draw, unbounded, 1300);
CHECK_FIELD(mfws_draw, clip_x0, 1304);
CHECK_FIELD(mfws_draw, clip_y0, 1308);
CHECK_FIELD(mfws_draw, clip_x1, 1312);
CHECK_FIELD(mfws_draw, clip_y1, 1316);
CHECK_FIELD(mfws_draw, verts, 1320);
CHECK_FIELD(mfws_draw, vok, 1328);
CHECK_FIELD(mfws_draw, count, 1336);
CHECK_FIELD(mfws_draw, strip, 1340);
_Static_assert(MFWS_OP_COLOR == 0 && MFWS_BLEND_NONE == 0 && MFWS_BLEND_STATE == 2 && MF_LOAD_CLEAR == 2,
               "draw and clear state");
CHECK_FIELD(pectin_draw_ops, setup, 0);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_LAYOUT(pectin_draw_ops, 40, 8);
CHECK_FIELD(pectin_draw_ops, prepare, 8);
CHECK_FIELD(pectin_draw_ops, render, 16);
CHECK_FIELD(pectin_draw_ops, log, 24);
CHECK_FIELD(pectin_draw_ops, session, 32);
#else
CHECK_LAYOUT(pectin_draw_ops, 32, 8);
CHECK_FIELD(pectin_draw_ops, render, 8);
CHECK_FIELD(pectin_draw_ops, log, 16);
CHECK_FIELD(pectin_draw_ops, session, 24);
#endif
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
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_FIELD(pectin_texture_ops, fields, 48);
CHECK_FIELD(pectin_texture_ops, texture, 56);
CHECK_FIELD(pectin_texture_ops, allocator, 72);
CHECK_FIELD(pectin_texture_ops, matches, 64);
CHECK_FIELD(pectin_texture_ops, copy, 80);
CHECK_FIELD(pectin_texture_ops, held_matches, 88);
CHECK_FIELD(pectin_texture_ops, begin, 96);
CHECK_LAYOUT(pectin_texture_ops, 112, 8);
CHECK_FIELD(pectin_texture_ops, wait, 104);
#else
CHECK_LAYOUT(pectin_texture_ops, 56, 8);
CHECK_FIELD(pectin_texture_ops, allocator, 48);
#endif
CHECK_LAYOUT(pectin_binding_status, 16, 8);
CHECK_FIELD(pectin_binding_status, reason, 0);
CHECK_FIELD(pectin_binding_status, ready, 8);
CHECK_LAYOUT(pectin_blur_copy, 8, 4);
CHECK_FIELD(pectin_blur_copy, offset, 0);
CHECK_FIELD(pectin_blur_copy, ready, 4);
CHECK_FIELD(pectin_blur_copy, allocate, 5);
#undef CHECK_LAYOUT
#undef CHECK_FIELD
#endif
