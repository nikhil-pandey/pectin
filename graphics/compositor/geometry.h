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

#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_footprint(const struct mfws_vertex *verts, const uint8_t *valid, uint32_t count,
                      const float *offsets, uint32_t taps, uint32_t width, uint32_t height, bool normalized,
                      float (*pad)(float, float, float), struct mf_rect *rect);
bool pectin_tracks_read(uint32_t handle, const float *next_mix, const uint32_t *count);
struct pectin_coverage pectin_cover(const struct mfws_vertex *verts, const uint8_t *valid, bool strip,
                                     uint32_t ntri, bool opaque, struct mf_rect clip,
                                     struct mf_rect touch[512], struct mf_rect full[256]);

static void
read_area(const struct mfws_draw *d, bool blur, struct read_area *a)
{
   const struct mfws_surface *s = &d->tex[0];
   if (!pectin_tracks_read(s->handle, &s->next_mix, &d->count))
      return;
   if (pectin_footprint(d->verts, NULL, d->count, d->blur_off, blur ? d->blur_taps : 0,
                        s->width, s->height, s->normalized, NULL, &a->rect))
      a->of = s;
}
#endif

/* Preserve native contraction for both the blur halo and the vertex transform. */
static float
scale_and_add(float coordinate, float scale, float halo)
{
   return coordinate * scale + halo;
}

#ifdef PECTIN_COMPOSITOR_COMPARISON
uint32_t pectin_vertices(const struct mfws_vertex *verts, const uint8_t *valid, uint32_t count, bool strip,
                         uint32_t width, uint32_t height, float (*transform)(float, float, float),
                         float *output, struct mf_rect *clip);

static uint32_t
emit_vertices(const struct mfws_draw *d, float *output, struct mf_rect *clip)
{
   return pectin_vertices(d->verts, d->vok, d->count, d->strip, d->dst.width, d->dst.height, scale_and_add,
                          output, clip);
}
#endif

struct pectin_blur_source {
   int taps, symmetry;
   uint32_t dst_width, dst_height, handle, width, height, pitch, offset;
   int format;
   bool clean, normalized, linear;
};
_Static_assert(sizeof(struct pectin_blur_source) == 44 && _Alignof(struct pectin_blur_source) == 4 &&
               offsetof(struct pectin_blur_source, taps) == 0 && offsetof(struct pectin_blur_source, symmetry) == 4 &&
               offsetof(struct pectin_blur_source, dst_width) == 8 && offsetof(struct pectin_blur_source, dst_height) == 12 &&
               offsetof(struct pectin_blur_source, handle) == 16 && offsetof(struct pectin_blur_source, width) == 20 &&
               offsetof(struct pectin_blur_source, height) == 24 && offsetof(struct pectin_blur_source, pitch) == 28 &&
               offsetof(struct pectin_blur_source, offset) == 32 && offsetof(struct pectin_blur_source, format) == 36 &&
               offsetof(struct pectin_blur_source, clean) == 40 && offsetof(struct pectin_blur_source, normalized) == 41 &&
               offsetof(struct pectin_blur_source, linear) == 42, "blur source");
_Static_assert(sizeof(struct blur_region) == 20 && _Alignof(struct blur_region) == 4 &&
               offsetof(struct blur_region, x) == 0 && offsetof(struct blur_region, y) == 4 &&
               offsetof(struct blur_region, w) == 8 && offsetof(struct blur_region, h) == 12 &&
               offsetof(struct blur_region, size) == 16, "blur crop");

#ifdef PECTIN_COMPOSITOR_COMPARISON
static struct pectin_blur_source
blur_source(const struct mfws_draw *d)
{
   const struct mfws_surface *s = &d->tex[0];
   return (struct pectin_blur_source){
      .taps = d->blur_taps, .symmetry = d->blur_sym, .dst_width = d->dst.width, .dst_height = d->dst.height,
      .handle = s->handle, .width = s->width, .height = s->height, .pitch = s->pitch,
      .offset = s->handle ? s->bo_offset : 0, .format = s->fmt, .clean = s->handle && s->gpu_clean,
      .normalized = s->normalized, .linear = s->linear,
   };
}

bool pectin_blur_source(struct pectin_blur_source, bool (*off)(const char *));
bool pectin_measure_blur(struct blur_region *, struct mf_rect, uint32_t (*size)(uint32_t, uint32_t));

static uint32_t
blur_size(uint32_t w, uint32_t h)
{
   return mf_surface_uif_size_fmt(w, h, MF_FORMAT_RGBA16F);
}

static bool
blur_region(const struct mfws_draw *d, struct blur_region *r)
{
   const struct mfws_surface *s = &d->tex[0];
   const struct pectin_blur_source source = blur_source(d);
   if (!pectin_blur_source(source, mfws_off))
      return false;
   struct mf_rect rect;
   if (!pectin_footprint(d->verts, d->vok, d->count, d->blur_off, d->blur_taps, s->width, s->height,
                         s->normalized, scale_and_add, &rect))
      return false;
   return pectin_measure_blur(r, rect, blur_size);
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
#if 0 /* Rust now supplies the original vertex pointers to coverage. */
static struct pectin_coverage_inputs
coverage_inputs(const struct mfws_draw *d)
{
   static struct mf_rect touch[512], full[256]; /* under g_lock */
   return (struct pectin_coverage_inputs){d->verts, d->vok, touch, full, d->strip};
}
#endif
#endif
