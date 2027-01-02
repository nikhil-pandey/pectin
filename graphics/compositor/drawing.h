/* Metal and V3D data projected by the Rust compositor. */
#ifndef PECTIN_DRAWING_H
#define PECTIN_DRAWING_H
#include "mfws.h"
#include "mfv3d.h"
#include <stddef.h>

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

/* Shared V3D buffer, command record and receipt fields. */
_Static_assert(MF_MAX_JOB_BOS == 64, "job BO capacity");

_Static_assert(MF_FORMAT_BGRA8_UNORM == 0 && MF_FORMAT_RGBA8_UNORM == 1 && MF_FORMAT_R32_UINT == 2 &&
               MF_FORMAT_RGBA16F == 3 && MF_FORMAT_BGR10A2_UNORM == 20, "raster formats");
CHECK_LAYOUT(mf_bo, 72, 8);
CHECK_FIELD(mf_bo, handle, 0);
CHECK_FIELD(mf_bo, offset, 4);
CHECK_FIELD(mf_bo, size, 8);
CHECK_FIELD(mf_bo, map, 16);
CHECK_FIELD(mf_bo, no_sync, 24);
CHECK_FIELD(mf_bo, no_post_sync, 25);
CHECK_FIELD(mf_bo, client_mapped, 26);
CHECK_FIELD(mf_bo, shared_read, 27);
CHECK_FIELD(mf_bo, binning, 28);
CHECK_FIELD(mf_bo, upload_bytes, 32);
CHECK_FIELD(mf_bo, name, 36);
CHECK_FIELD(mf_bo, surface_id, 68);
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
_Static_assert(sizeof(struct mf_rect) == sizeof(int[4]) && offsetof(struct mf_rect, x0) == 0 &&
               offsetof(struct mf_rect, y0) == sizeof(int) && offsetof(struct mf_rect, x1) == 2 * sizeof(int) &&
               offsetof(struct mf_rect, y1) == 3 * sizeof(int), "scanout damage rectangles");
_Static_assert(sizeof(enum mf_load_action) == 4 && _Alignof(enum mf_load_action) == 4 && MF_LOAD_CLEAR == 2,
               "native clear action");
_Static_assert(MF_PART_FAILED == UINT64_MAX && _Alignof(uint64_t) == 8, "AIR receipt");
_Static_assert(MF_PART_DONE == 1, "synchronous receipt");
_Static_assert(MF_LOAD_LOAD == 1, "load action");
_Static_assert(sizeof(struct mf_render_pipeline) == 256 && _Alignof(struct mf_render_pipeline) == 8,
               "native pipeline array stride");

#undef CHECK_LAYOUT
#undef CHECK_FIELD
#endif
