#include "stage.h"
#include <assert.h>
#include <string.h>

#define normalise reference_normalise
#include "stage_reference.inc"
#undef normalise

static void
compare(const struct mfws_draw *draw)
{
   struct stage_draw c, rust;
   bool accepted = reference_normalise(draw, &c);
   assert(accepted == normalise(draw, &rust));
   if (!accepted)
      return;
   assert(c.op == rust.op && c.ntex == rust.ntex);
   for (int i = 0; i < 2; ++i) {
      assert(c.in[i] == rust.in[i]);
      assert(c.used[i] == rust.used[i]);
      assert(c.fmt[i] == rust.fmt[i]);
   }
}

static void compare_raster(const struct mfws_draw *d)
{
   struct pectin_raster expected;
   int status = reference_raster(d, &expected);
   struct pectin_raster actual = raster_plan(d, (512u << 10) / (3 * 40u));
   assert(status == actual.status);
   if (status == PECTIN_DRAW)
      assert(!memcmp(&expected, &actual, sizeof(expected)));
}

static void check_raster(void)
{
   struct mfws_draw d = {.dst = {.width = 640, .height = 480}, .clip_x0 = -3, .clip_y0 = 2,
                         .clip_x1 = 400, .clip_y1 = 512, .count = 6};
   for (d.dst.fmt = 0; d.dst.fmt <= MFWS_FMT_RG16U; ++d.dst.fmt) {
      for (d.blend = 0; d.blend <= MFWS_BLEND_ADC; ++d.blend) {
         for (int mask = 0; mask <= 255; ++mask) {
            d.write_mask = mask;
            compare_raster(&d);
         }
         d.write_mask = 0;
         for (unsigned i = 0; i < 6; ++i) {
            for (unsigned v = 0; v <= 11; ++v) {
               d.blend_state[i] = v;
               compare_raster(&d);
            }
            d.blend_state[i] = 0;
         }
      }
   }
   d.dst.fmt = MFWS_FMT_RGBA8;
   d.blend = MFWS_BLEND_NONE;
   uint32_t counts[] = {0, 1, 2, 3, 4, 5, 4371, 4372, 13107, 13110, UINT32_MAX};
   for (d.strip = 0; d.strip <= 1; ++d.strip)
      for (unsigned i = 0; i < sizeof(counts) / sizeof(*counts); ++i) {
         d.count = counts[i];
         d.clip_x1 = 640;
         compare_raster(&d);
         d.clip_x1 = 0;
         compare_raster(&d);
      }
}

int main(void)
{
   check_raster();
   /* record_draw checked the blend range immediately after normalise. */
   struct mfws_draw color = {.fs = MFWS_FS_COLOR};
   for (color.blend = MFWS_BLEND_NONE - 1; color.blend <= MFWS_BLEND_ADC + 1; ++color.blend) {
      struct stage_draw stages;
      assert(reference_normalise(&color, &stages));
      assert(normalise(&color, &stages) == (color.blend >= MFWS_BLEND_NONE && color.blend <= MFWS_BLEND_ADC));
   }
   for (int value = -2; value < 16; ++value) {
      assert(v3d_factor(value) == pectin_v3d_factor(value));
      assert(v3d_mode(value) == pectin_v3d_mode(value));
   }
   struct mfws_draw draw = {.tex = {{.fmt = MFWS_FMT_BGRA8, .bpp = 1}, {.fmt = MFWS_FMT_X420}},
                            .blur_taps = 1};
   for (draw.fs = -1; draw.fs <= MFWS_FS_SHADOW_ALPHA + 1; ++draw.fs)
      for (draw.op = -1; draw.op <= MFWS_OP_COUNT; ++draw.op)
         for (draw.texfn = -1; draw.texfn <= MFWS_TF_CM4 + 1; ++draw.texfn)
            for (draw.in[0] = -1; draw.in[0] <= MFWS_IN_COUNT; ++draw.in[0])
               for (draw.in[1] = -1; draw.in[1] <= MFWS_IN_COUNT; ++draw.in[1])
                  compare(&draw);

   draw.fs = 0;
   draw.op = MFWS_OP_BLUR;
   draw.texfn = 0;
   for (draw.blur_taps = 0; draw.blur_taps <= 9; ++draw.blur_taps)
      for (draw.blur_sym = -1; draw.blur_sym <= 3; ++draw.blur_sym)
         compare(&draw);
}
