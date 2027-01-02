/* Locked draw operations. Rust projects fields from one live draw.
 * Texture metadata is disjoint from order.h storage.
 * Inline wrappers and mappings stay live until the job retires. */
#ifndef PECTIN_DRAWING_H
#define PECTIN_DRAWING_H
#include "order.h"

struct pectin_texture_ops {
   const struct pectin_order *order;
   struct pectin_foreign *foreign;
   const struct pectin_history *synced;
   struct pectin_snapshot *uploads, *cache;
   struct pectin_upload_pool *pool;
   const struct pectin_upload_ops *allocator;
};

/* Enter unlocked. The draw stays live until submission returns. */
struct pectin_draw_ops {
   const struct pectin_setup *setup;
   const struct pectin_render_ops *render;
   const struct pectin_session *session;
};

_Static_assert(MFWS_OPEN == -1, "open drawing status");
#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
/* Public vertices, coverage bounds and draw descriptors. */
CHECK_LAYOUT(mfws_vertex, 40, 4);
CHECK_FIELD(mfws_vertex, x, 0);
CHECK_FIELD(mfws_vertex, y, 4);
CHECK_FIELD(mfws_vertex, u0, 8);
CHECK_FIELD(mfws_vertex, v0, 12);
CHECK_FIELD(mfws_vertex, r, 24);
CHECK_FIELD(mfws_vertex, g, 28);
CHECK_FIELD(mfws_vertex, b, 32);
CHECK_FIELD(mfws_vertex, a, 36);
CHECK_LAYOUT(mf_rect, 16, 4);
CHECK_FIELD(mf_rect, x0, 0);
CHECK_FIELD(mf_rect, y0, 4);
CHECK_FIELD(mf_rect, x1, 8);
CHECK_FIELD(mf_rect, y1, 12);
_Static_assert(MFWS_FS_COLOR == 1 && MFWS_FS_TEX == 2 && MFWS_FS_TEX_ALPHA == 3 &&
               MFWS_FS_TEX_MASK == 4 && MFWS_FS_SHADOW_ALPHA == 5, "fragment shorthands");
_Static_assert(MFWS_BLEND_NONE == 0 && MFWS_BLEND_ADC == 8, "blend range");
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
CHECK_LAYOUT(pectin_draw_ops, 24, 8);
CHECK_FIELD(pectin_draw_ops, render, 8);
CHECK_FIELD(pectin_draw_ops, session, 16);
CHECK_FIELD(pectin_texture_ops, order, 0);
CHECK_FIELD(pectin_texture_ops, foreign, 8);
CHECK_FIELD(pectin_texture_ops, synced, 16);
CHECK_FIELD(pectin_texture_ops, uploads, 24);
CHECK_FIELD(pectin_texture_ops, cache, 32);
CHECK_FIELD(pectin_texture_ops, pool, 40);
CHECK_LAYOUT(pectin_texture_ops, 56, 8);
CHECK_FIELD(pectin_texture_ops, allocator, 48);
#undef CHECK_LAYOUT
#undef CHECK_FIELD
#endif
