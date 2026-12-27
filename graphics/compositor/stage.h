/* Private draw-stage adapter for the Rust compositor. */
#ifndef PECTIN_STAGE_H
#define PECTIN_STAGE_H
#include "mfws.h"
#include <stdbool.h>
#include <stddef.h>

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
