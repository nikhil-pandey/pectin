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

struct pectin_raster pectin_raster_plan(int fmt, int blend, struct pectin_blend_state state, uint8_t write_mask,
                                        int x0, int y0, int x1, int y1, uint32_t width, uint32_t height,
                                        uint32_t count, bool strip, uint32_t triangle_limit);

static inline struct pectin_raster
raster_plan(const struct mfws_draw *d, uint32_t triangle_limit)
{
   struct pectin_blend_state state = {0};
   if (d->blend == MFWS_BLEND_STATE)
      for (int i = 0; i < 6; ++i)
         state.bytes[i] = d->blend_state[i];
   return pectin_raster_plan(d->dst.fmt, d->blend, state, d->write_mask, d->clip_x0, d->clip_y0,
                             d->clip_x1, d->clip_y1, d->dst.width, d->dst.height, d->count, d->strip,
                             triangle_limit);
}

/* Normalised draw: the stage model */
struct stage_draw {
   int op, in[2];
   int ntex;                  /* texture slots bound: highest used + 1 */
   bool used[2];
   int fmt[2];
};

struct pectin_stages {
   int op, in[2], count; /* count = -1 for an unsupported draw */
};

_Static_assert(sizeof(struct pectin_stages) == 16 && _Alignof(struct pectin_stages) == 4, "pectin_stages layout");
_Static_assert(offsetof(struct pectin_stages, op) == 0, "pectin_stages.op");
_Static_assert(offsetof(struct pectin_stages, in) == 4, "pectin_stages.in");
_Static_assert(offsetof(struct pectin_stages, count) == 12, "pectin_stages.count");

struct pectin_stages pectin_stages(int fs, int op, int first, int second, int texfn, int taps, int symmetry);
int pectin_v3d_factor(int factor);
int pectin_v3d_mode(int mode);

static inline bool
normalise(const struct mfws_draw *d, struct stage_draw *n)
{
   const bool explicit_stages = d->fs == 0;
   const bool blur = explicit_stages && d->op == MFWS_OP_BLUR;
   struct pectin_stages stages = pectin_stages(d->fs, explicit_stages ? d->op : 0,
                                               explicit_stages ? d->in[0] : 0, explicit_stages ? d->in[1] : 0,
                                               d->texfn, blur ? d->blur_taps : 0, blur ? d->blur_sym : 0);
   if (stages.count < 0)
      return false;
   *n = (struct stage_draw){.op = stages.op, .in = {stages.in[0], stages.in[1]}};
   for (int i = 0; i < stages.count; ++i) {
      if (mfws_in_textured(n->in[i])) {
         const struct mfws_surface *s = &d->tex[i];
         n->ntex = i + 1;
         n->used[i] = true;
         n->fmt[i] = s->fmt == MFWS_FMT_BGRA8 && s->bpp == 1 ? MFWS_FMT_R8 : s->fmt;
      }
   }
   return true;
}
#endif
