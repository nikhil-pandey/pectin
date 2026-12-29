/* Private draw-stage adapter for the Rust compositor. */
#ifndef PECTIN_STAGE_H
#define PECTIN_STAGE_H
#include "mfws.h"
#include <stdbool.h>
#include <stddef.h>

/* Shader-side blend (SB_HW: the TLB blends, or nothing) */
enum { SB_HW = 0, SB_REPLACE, SB_SOVER, SB_STATE, SB_PLUSD, SB_VCM, SB_CDG, SB_SDFU, SB_DRK, SB_ADC };

enum { PECTIN_REJECT, PECTIN_SKIP, PECTIN_DRAW };
struct pectin_raster {
   int status, sb, hw, custom, f[6];
   uint32_t wm, wdis;
   int x0, y0, x1, y1;
   uint32_t ntri;
};

struct pectin_blend_state { uint8_t bytes[6]; };

_Static_assert(sizeof(struct pectin_blend_state) == 6 && _Alignof(struct pectin_blend_state) == 1 &&
               offsetof(struct pectin_blend_state, bytes) == 0, "blend state");
_Static_assert(sizeof(struct pectin_raster) == 68 && _Alignof(struct pectin_raster) == 4, "raster plan");
_Static_assert(offsetof(struct pectin_raster, status) == 0, "raster.status");
_Static_assert(offsetof(struct pectin_raster, sb) == 4, "raster.sb");
_Static_assert(offsetof(struct pectin_raster, hw) == 8, "raster.hw");
_Static_assert(offsetof(struct pectin_raster, custom) == 12, "raster.custom");
_Static_assert(offsetof(struct pectin_raster, f) == 16, "raster.f");
_Static_assert(offsetof(struct pectin_raster, wm) == 40, "raster.wm");
_Static_assert(offsetof(struct pectin_raster, wdis) == 44, "raster.wdis");
_Static_assert(offsetof(struct pectin_raster, x0) == 48, "raster.x0");
_Static_assert(offsetof(struct pectin_raster, y0) == 52, "raster.y0");
_Static_assert(offsetof(struct pectin_raster, x1) == 56, "raster.x1");
_Static_assert(offsetof(struct pectin_raster, y1) == 60, "raster.y1");
_Static_assert(offsetof(struct pectin_raster, ntri) == 64, "raster.ntri");

struct pectin_raster_fields {
   int format, blend;
   struct pectin_blend_state state;
   uint8_t mask;
   int clip[4];
   uint32_t target[2], vertices;
   bool strip;
};
_Static_assert(sizeof(struct pectin_raster_fields) == 48 && _Alignof(struct pectin_raster_fields) == 4,
               "raster fields");
#define CHECK_RASTER(field, offset) _Static_assert(offsetof(struct pectin_raster_fields, field) == offset, #field)
CHECK_RASTER(format, 0);
CHECK_RASTER(blend, 4);
CHECK_RASTER(state, 8);
CHECK_RASTER(mask, 14);
CHECK_RASTER(clip, 16);
CHECK_RASTER(target, 32);
CHECK_RASTER(vertices, 40);
CHECK_RASTER(strip, 44);
#undef CHECK_RASTER

static inline struct pectin_raster_fields
raster_fields(const struct mfws_draw *d)
{
   struct pectin_blend_state state = {0};
   if (d->blend == MFWS_BLEND_STATE)
      for (int i = 0; i < 6; ++i)
         state.bytes[i] = d->blend_state[i];
   return (struct pectin_raster_fields){
      d->dst.fmt, d->blend, state, d->write_mask, {d->clip_x0, d->clip_y0, d->clip_x1, d->clip_y1},
      {d->dst.width, d->dst.height}, d->count, d->strip,
   };
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
struct pectin_raster pectin_raster_plan(struct pectin_raster_fields, uint32_t triangle_limit);

static inline struct pectin_raster
raster_plan(const struct mfws_draw *d, uint32_t triangle_limit)
{
   return pectin_raster_plan(raster_fields(d), triangle_limit);
}
#endif

/* Normalised draw: the stage model */
struct stage_draw {
   int op, in[2];
   int ntex;                  /* texture slots bound: highest used + 1 */
   bool used[2];
   int fmt[2];
};

_Static_assert(sizeof(struct stage_draw) == 28 && _Alignof(struct stage_draw) == 4, "stage layout");
_Static_assert(offsetof(struct stage_draw, op) == 0 && offsetof(struct stage_draw, in) == 4 &&
               offsetof(struct stage_draw, ntex) == 12 && offsetof(struct stage_draw, used) == 16 &&
               offsetof(struct stage_draw, fmt) == 20, "stage fields");

struct pectin_texture_format {
   int format;
   uint32_t bpp;
};

_Static_assert(sizeof(struct pectin_texture_format) == 8 && _Alignof(struct pectin_texture_format) == 4 &&
               offsetof(struct pectin_texture_format, format) == 0 && offsetof(struct pectin_texture_format, bpp) == 4,
               "texture format");
_Static_assert(MFWS_BLEND_NONE == 0 && MFWS_BLEND_ADC == 8, "blend range");

static inline struct pectin_texture_format
stage_format(const void *draw, uint32_t slot)
{
   const struct mfws_draw *d = draw;
   const struct mfws_surface *s = &d->tex[slot];
   return (struct pectin_texture_format){s->fmt, s->fmt == MFWS_FMT_BGRA8 ? s->bpp : 0};
}

struct pectin_stage_fields {
   int fs, op, inputs[2], texfn, taps, symmetry;
   const int *blend;
};
_Static_assert(sizeof(struct pectin_stage_fields) == 40 && _Alignof(struct pectin_stage_fields) == 8,
               "stage fields");
#define CHECK_STAGE(field, offset) _Static_assert(offsetof(struct pectin_stage_fields, field) == offset, #field)
CHECK_STAGE(fs, 0);
CHECK_STAGE(op, 4);
CHECK_STAGE(inputs, 8);
CHECK_STAGE(texfn, 16);
CHECK_STAGE(taps, 20);
CHECK_STAGE(symmetry, 24);
CHECK_STAGE(blend, 32);
#undef CHECK_STAGE

static inline struct pectin_stage_fields
stage_fields(const struct mfws_draw *d)
{
   const bool explicit_stages = d->fs == 0;
   const bool blur = explicit_stages && d->op == MFWS_OP_BLUR;
   return (struct pectin_stage_fields){
      d->fs, explicit_stages ? d->op : 0, {explicit_stages ? d->in[0] : 0, explicit_stages ? d->in[1] : 0},
      d->texfn, blur ? d->blur_taps : 0, blur ? d->blur_sym : 0, &d->blend,
   };
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_stages(struct pectin_stage_fields, const void *draw,
                   struct pectin_texture_format (*texture)(const void *, uint32_t), struct stage_draw *stages);
int pectin_v3d_factor(int factor);
int pectin_v3d_mode(int mode);

static inline bool
normalise(const struct mfws_draw *d, struct stage_draw *n)
{
   return pectin_stages(stage_fields(d), d, stage_format, n);
}
#endif
#endif
