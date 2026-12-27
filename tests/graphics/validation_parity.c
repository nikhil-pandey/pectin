#include "validation.h"
#include <assert.h>
#include <stdio.h>
#include <math.h>
#include <string.h>
#include "validation_reference.inc"

static unsigned cases;
static void compare(const char *expected, const char *got)
{
   assert((!expected && !got) || (expected && got && !strcmp(expected, got)));
   ++cases;
}

static struct mfws_surface surface(void)
{
   return (struct mfws_surface){
      .handle = 1, .va = 16, .width = 8, .height = 4, .pitch = 128, .len = 1024, .bpp = 4,
      .alpha_off = 512, .alpha_pitch = 16, .c_width = 4, .c_height = 2, .normalized = 1, .linear = 1,
      .next_width = 4, .next_height = 2, .next_pitch = 64, .next_offset = 512,
      .cpu = &cases, .alpha_cpu = &cases,
   };
}

static void check_bounds(struct mfws_draw *d, struct stage_draw n, int t, struct mfws_surface s)
{
   d->tex[t] = s;
   compare(reference_texture(d, n, t), validate_texture(d, &n, t));
   struct mfws_draw target = {.dst = s};
   compare(reference_target(&target, n), validate_target(&target, &n));
}

static void check_display(void)
{
   const float colors[][4] = {
      {0, 0, 0, 0}, {-1, -0.0f, 0, -2}, {1, 2, -1, 0.5f}, {NAN, -INFINITY, INFINITY, 0},
   };
   const int counts[] = {-1, 0, 1, 96, 97};
   float positions[60];
   reference_copy(positions);
   struct pectin_quad copy = pectin_full_quad(0, 0, (struct pectin_color){0}, true);
   assert(!memcmp(positions, &copy, sizeof(copy)));

   for (int fmt = -1; fmt <= MFWS_FMT_RG16U + 1; ++fmt) {
      for (unsigned bits = 0; bits < 512; ++bits) {
         struct mfws_surface dst = surface();
         dst.fmt = fmt;
         if (bits & 1) dst.handle = 0;
         if (bits & 2) dst.va = 0;
         if (bits & 4) dst.bo_offset = 1;
         if (bits & 8) dst.pitch = 31;
         if (bits & 16) dst.bpp = 1;
         if (bits & 32) dst.width = 8193;
         if (bits & 64) dst.height = 8193;
         if (bits & 128) dst.len = UINT32_MAX;
         if (bits & 256) dst.bo_offset = UINT32_MAX - 3;
         for (unsigned k = 0; k < sizeof colors / sizeof colors[0]; ++k) {
            float color[4];
            struct mfws_vertex vertices[6];
            int action = reference_clear(&dst, colors[k], color, vertices);
            struct pectin_clear plan = plan_clear(&dst, colors[k]);
            assert((int)plan.action == action);
            assert(!memcmp(color, plan.color.rgba, sizeof color));
            if (action == PECTIN_CLEAR_DRAW) {
               struct pectin_quad quad = pectin_full_quad(dst.width, dst.height, plan.color, false);
               assert(!memcmp(vertices, quad.vertices, sizeof vertices));
            }
         }
         for (int f = 0; f <= MFWS_FMT_RGBA16F; ++f) {
            struct mfws_surface src = surface();
            src.fmt = f;
            src.handle = (bits >> 1) % 3;
            assert(pectin_display_pair(display_fields(&src), display_storage(&dst)) == reference_pair(&src, &dst));
            for (unsigned i = 0; i < sizeof counts / sizeof counts[0]; ++i)
               assert(pectin_tile_copy(display_fields(&src), display_fields(&dst), counts[i]) ==
                      reference_tiles(&src, &dst, counts[i]));
         }
      }
   }
}

int main(void)
{
   check_display();
   const int taps[] = {-1, 0, 1, 8, 9, 101, 102, 164, 165};
   struct mfws_draw d = {.dst = surface()};
   struct stage_draw n = {.ntex = 2, .used = {true, true}};
   for (n.op = 0; n.op < MFWS_OP_COUNT; ++n.op) {
      for (d.dst.fmt = -1; d.dst.fmt <= MFWS_FMT_RG16U; ++d.dst.fmt)
         for (d.blend = 0; d.blend <= MFWS_BLEND_ADC; ++d.blend)
            for (d.copy_edge = -1; d.copy_edge <= 5; ++d.copy_edge)
               for (unsigned j = 0; j < sizeof(taps) / sizeof(*taps); ++j) {
                  d.blur_taps = taps[j];
                  n.fmt[0] = j & 1 ? MFWS_FMT_RGBA16F_RAW : MFWS_FMT_BGRA8;
                  n.fmt[1] = j == 2 ? MFWS_FMT_RG16U : MFWS_FMT_R8;
                  compare(reference_target(&d, n), validate_target(&d, &n));
               }
      for (int t = 0; t < 2; ++t) {
         for (int fmt = -1; fmt <= MFWS_FMT_RG16U; ++fmt) {
            n.fmt[1-t] = 0;
            n.fmt[t] = fmt;
            for (int backing = 0; backing < 4; ++backing) {
               struct mfws_surface s = surface();
               s.fmt = fmt;
               s.handle = backing == 3 ? 2 : backing;
               s.next_mix = backing == 3 ? 0.5f : 0.0f;
               check_bounds(&d, n, t, s);
#define CHANGE(field, value) do { \
   struct mfws_surface v = s; \
   v.field = (value); \
   check_bounds(&d, n, t, v); \
} while (0)
               CHANGE(va, 0);
               CHANGE(bpp, 1);
               CHANGE(bo_offset, 2);
               CHANGE(bo_offset, UINT32_MAX - 3);
               CHANGE(width, 0);
               CHANGE(width, UINT32_MAX);
               CHANGE(height, 0);
               CHANGE(height, 8193);
               CHANGE(pitch, 3);
               CHANGE(pitch, 126);
               CHANGE(len, 511);
               CHANGE(len, 512);
               CHANGE(alpha_off, 514);
               CHANGE(alpha_off, 513);
               CHANGE(alpha_pitch, 7);
               CHANGE(alpha_pitch, 14);
               CHANGE(cpu, NULL);
               CHANGE(alpha_cpu, NULL);
               CHANGE(c_width, 0);
               CHANGE(c_height, 5);
               CHANGE(next_mix, 1);
               CHANGE(normalized, 0);
               CHANGE(linear, 0);
               CHANGE(next_width, 0);
               CHANGE(next_height, UINT32_MAX);
               CHANGE(next_pitch, 1);
               CHANGE(next_offset, 3);
#undef CHANGE
            }
         }
      }
   }
   printf("%u draw and texture validation cases matched\n", cases);
}
