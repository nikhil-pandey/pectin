/* Private adapters for the compositor's read tracking and tile coverage.
 * Included after the native batch and blur_region definitions in mfws.c. */
#ifndef PECTIN_GEOMETRY_H
#define PECTIN_GEOMETRY_H
#include <stddef.h>
#include <stdbool.h>
#include "mfws.h"

struct pectin_coverage {
   int touched, full;
};

_Static_assert(sizeof(struct mfws_vertex) == 40 && _Alignof(struct mfws_vertex) == 4 &&
               offsetof(struct mfws_vertex, x) == 0 && offsetof(struct mfws_vertex, y) == 4 &&
               offsetof(struct mfws_vertex, u0) == 8 && offsetof(struct mfws_vertex, v0) == 12, "vertex coordinates");
_Static_assert(sizeof(struct mf_rect) == 16 && _Alignof(struct mf_rect) == 4 &&
               offsetof(struct mf_rect, x0) == 0 && offsetof(struct mf_rect, y0) == 4 &&
               offsetof(struct mf_rect, x1) == 8 && offsetof(struct mf_rect, y1) == 12, "coverage bounds");
_Static_assert(sizeof(struct pectin_coverage) == 8 && _Alignof(struct pectin_coverage) == 4 &&
               offsetof(struct pectin_coverage, touched) == 0 && offsetof(struct pectin_coverage, full) == 4,
               "coverage counts");

bool pectin_footprint(const struct mfws_vertex *verts, const uint8_t *valid, uint32_t count,
                      const float *offsets, uint32_t taps, uint32_t width, uint32_t height, bool normalized,
                      float (*pad)(float, float, float), struct mf_rect *rect);
struct pectin_coverage pectin_cover(const struct mfws_vertex *verts, const uint8_t *valid, bool strip,
                                     uint32_t ntri, bool opaque, struct mf_rect clip,
                                     struct mf_rect touch[512], struct mf_rect full[256]);

static void
read_area(const struct mfws_draw *d, bool blur, struct read_area *a)
{
   const struct mfws_surface *s = &d->tex[0];
   if (!s->handle || s->next_mix > 0.0f || !d->count)
      return;
   if (pectin_footprint(d->verts, NULL, d->count, d->blur_off, blur ? d->blur_taps : 0,
                        s->width, s->height, s->normalized, NULL, &a->rect))
      a->of = s;
}

/* Preserve native contraction for both the blur halo and the vertex transform. */
static float
scale_and_add(float coordinate, float scale, float halo)
{
   return coordinate * scale + halo;
}

uint32_t pectin_vertices(const struct mfws_vertex *verts, const uint8_t *valid, uint32_t count, bool strip,
                         uint32_t width, uint32_t height, float (*transform)(float, float, float),
                         float *output, struct mf_rect *clip);

static uint32_t
emit_vertices(const struct mfws_draw *d, float *output, struct mf_rect *clip)
{
   return pectin_vertices(d->verts, d->vok, d->count, d->strip, d->dst.width, d->dst.height, scale_and_add,
                          output, clip);
}

static bool
blur_region(const struct mfws_draw *d, struct blur_region *r)
{
   const struct mfws_surface *s = &d->tex[0];
   if (d->blur_taps != 4 || d->blur_sym != 2 || d->dst.width != 64 || d->dst.height != 64 ||
       !s->handle || !s->gpu_clean || !s->normalized || s->fmt != MFWS_FMT_RGBA16F_RAW || !s->linear ||
       ((s->pitch | s->bo_offset) & 63) || !s->width || !s->height ||
       s->width > 8192 || s->height > 8192 || mfws_off("blurtmu"))
      return false;
   struct mf_rect rect;
   if (!pectin_footprint(d->verts, d->vok, d->count, d->blur_off, d->blur_taps, s->width, s->height,
                         s->normalized, scale_and_add, &rect))
      return false;
   r->x = rect.x0;
   r->y = rect.y0;
   r->w = rect.x1 - rect.x0;
   r->h = rect.y1 - rect.y0;
   r->size = mf_surface_uif_size_fmt(r->w, r->h, MF_FORMAT_RGBA16F);
   /* Preserve the measured limit for 16 bilinear taps on 64x64, including halo and alignment. */
   return r->w <= 80 && r->h <= 80 && r->size != 0;
}

static void
cover_locked(const struct mfws_draw *d, uint32_t ntri, bool opaque, int x0, int y0, int x1, int y1)
{
   static struct mf_rect touch[512], full[256]; /* under g_lock */
   const struct mf_rect all = { x0, y0, x1, y1 };
   struct pectin_coverage counts = pectin_cover(d->verts, d->vok, d->strip, ntri, opaque, all, touch, full);
   if (counts.touched < 0)
      mf_job_cover(&g_batch.job, &all, 1, NULL, 0);
   else
      mf_job_cover(&g_batch.job, touch, counts.touched, full, counts.full);
}
#endif
