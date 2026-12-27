/* Compare mfws.c geometry before the rectangles reach the V3D encoder. */
#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include "mfws.h"

struct mf_rect { int x0, y0, x1, y1; };
struct read_area { const struct mfws_surface *of; struct mf_rect rect; };
struct blur_region { uint32_t x, y, w, h, size; };
static struct { int job; } g_batch;
static struct result {
   struct mf_rect touched[512], full[256];
   uint32_t nt, nf;
   bool whole;
} result;

static void
mf_job_cover(int *job, const struct mf_rect *touch, uint32_t nt, const struct mf_rect *full, uint32_t nf)
{
   assert(job == &g_batch.job && nt <= 512 && nf <= 256);
   result.nt = nt;
   result.nf = nf;
   result.whole = full == NULL;
   memcpy(result.touched, touch, nt * sizeof(*touch));
   if (nf)
      memcpy(result.full, full, nf * sizeof(*full));
}

static bool mfws_off(const char *word) { assert(!strcmp(word, "blurtmu")); return false; }
enum { MF_FORMAT_RGBA16F };
static uint32_t mf_surface_uif_size_fmt(uint32_t w, uint32_t h, int fmt)
{
   assert(fmt == MF_FORMAT_RGBA16F);
   return w * h * 8;
}

#include "geometry_reference.inc"
#include "geometry.h"

static unsigned cases;
static void
compare(struct mfws_draw *draw)
{
   uint32_t triangles = draw->count < 3 ? 0 : draw->strip ? draw->count - 2 : draw->count / 3;
   /* The largest strip expands almost threefold. */
   static float native[513 * 3 * 3 * 10], rust[513 * 3 * 3 * 10];
   {
      struct mf_rect clip = {1, 3, 257, 450}, actual = clip;
      const size_t bytes = triangles * 3 * sizeof(struct mfws_vertex);
      assert(bytes <= sizeof(native));
      memset(native, 0xa5, bytes);
      memset(rust, 0xa5, bytes);
      /* Vary the viewport independently of the 64x64 blur target. */
      struct mfws_draw viewport = *draw;
      viewport.dst.width = draw->tex[0].width;
      viewport.dst.height = draw->tex[0].height;
      uint32_t n = reference_vertices(&viewport, triangles, native, &clip);
      assert(n == emit_vertices(&viewport, rust, &actual));
      assert(!memcmp(native, rust, bytes) && !memcmp(&clip, &actual, sizeof(clip)));
   }
   for (unsigned mode = 0; mode < 2; ++mode) {
      struct read_area a = {0}, b = {0};
      reference_read_area(draw, mode, &a);
      read_area(draw, mode, &b);
      assert(a.of == b.of && !memcmp(&a.rect, &b.rect, sizeof(a.rect)));
      reference_cover(draw, triangles, mode, 1, 3, 257, 450);
      struct result expected = result;
      cover_locked(draw, triangles, mode, 1, 3, 257, 450);
      assert(expected.nt == result.nt && expected.nf == result.nf && expected.whole == result.whole);
      assert(!memcmp(expected.touched, result.touched, result.nt * sizeof(struct mf_rect)));
      assert(!memcmp(expected.full, result.full, result.nf * sizeof(struct mf_rect)));
   }
   struct blur_region a = {0}, b = {0};
   bool cropped = reference_blur_region(draw, &a);
   assert(cropped == blur_region(draw, &b));
   if (cropped)
      assert(!memcmp(&a, &b, sizeof(a)));
   cases++;
}

int main(void)
{
   struct mfws_vertex v[513 * 3] = {0};
   uint8_t valid[513 * 3];
   memset(valid, 1, sizeof(valid));
   struct mfws_draw d = {.verts = v, .blur_taps = 4, .blur_sym = 2, .dst = {.width = 64, .height = 64}};
   d.tex[0] = (struct mfws_surface){.handle = 2, .width = 257, .height = 123, .pitch = 2112,
                                   .fmt = MFWS_FMT_RGBA16F_RAW, .normalized = 1, .gpu_clean = 1, .linear = 1};
   const int order[] = {0, 1, 2, 2, 1, 3};
   for (unsigned i = 0; i < 513 * 3; ++i) {
      int corner = order[i % 6];
      v[i].r = (float)i;
      v[i].x = (corner & 1) ? 240.5625f : 1.4375f;
      v[i].y = (corner & 2) ? 467 : 17.5f;
      v[i].u0 = (corner & 1) ? 0.25f : 0.1f;
      v[i].v0 = (corner & 2) ? 0.375f : -0.1f;
   }
   for (d.strip = 0; d.strip <= 1; ++d.strip) {
      for (d.count = 0; d.count <= 513 * 3; ++d.count)
         compare(&d);
      d.count = 6;
      d.vok = valid;
      for (unsigned mask = 0; mask < 64; mask++) {
         for (unsigned i = 0; i < 6; ++i)
            valid[i] = (mask >> i) & 1;
         compare(&d);
      }
      d.vok = NULL;
   }
   d.strip = 0;
   const float values[] = {NAN, INFINITY, -INFINITY, -1e6f, 1e6f, -0.0f, 0.0f, 0.4375f, 0.5625f, 1, 2, 0.3f};
   for (unsigned i = 0; i < sizeof(values) / sizeof(*values); ++i) {
      struct mfws_vertex saved = v[0];
      v[0].u0 = v[0].x = values[i];
      compare(&d);
      v[0] = saved;
   }
   for (unsigned i = 1; i <= 8192; ++i) {
      d.tex[0].width = i;
      d.tex[0].height = 8193 - i;
      d.blur_off[0] = 0.75f / i;
      d.blur_off[3] = -0.25f / d.tex[0].height;
      for (unsigned j = 0; j < 6; ++j) {
         v[j].u0 = (float)(i % 129 + j * 11) / i;
         v[j].v0 = (float)(i % 63 + j * 7) / d.tex[0].height;
      }
      compare(&d);
   }
   printf("%u compositor geometry cases matched\n", cases);
}
