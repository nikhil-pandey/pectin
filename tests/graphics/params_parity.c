/* Compare the full UBO reservation, including the tail of each program. */
#include "params.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "params_reference.inc"

static void
fill(void *data, size_t bytes, unsigned seed)
{
   unsigned char *p = data;
   for (size_t i = 0; i < bytes; ++i)
      p[i] = seed + i * 37 + i / 31;
}

static void
compare(const void *expected, const void *actual, size_t bytes, int op, int fmt, unsigned variant)
{
   if (memcmp(expected, actual, bytes) == 0)
      return;
   const unsigned char *a = expected, *b = actual;
   for (size_t i = 0; i < bytes; ++i) {
      if (a[i] != b[i]) {
         fprintf(stderr, "op %d fmt %d variant %u byte %zu: %02x != %02x\n",
                 op, fmt, variant, i, a[i], b[i]);
         abort();
      }
   }
}

static void
check_params(int op, int fmt, unsigned variant)
{
   static const uint32_t dimensions[] = {1, 2, 3, 4, 5, 7, 19, 8192};
   static const float mix[] = {0.0f, 1.0f, -0.0f, 0.25f, -0.5f, NAN};
   const uint32_t pitch[] = {17, 0x80000000u}, alpha_off[] = {0xfffffff0u, 43}, alpha_pitch[] = {3, 512};
   const unsigned used = variant & 3;
   const unsigned programs = used & (variant >> 2);
   const uint32_t bytes = PARAM_STRIDE * (1 + (programs & 1) + (programs >> 1));
   const uint64_t cp_key = ((programs & 1) ? (UINT64_C(31) << 47) : 0)
                         | ((programs & 2) ? (UINT64_C(1) << 52) : 0);
   const int sb = variant & 16 ? SB_VCM : SB_HW;
   const uint32_t mask = variant >> 4;

   struct stage_draw stages = {
      .op = op, .ntex = (used & 2) ? 2 : (int)used,
      .used = {used & 1, used & 2}, .fmt = {fmt, MFWS_FMT_X420 - fmt},
   };
   struct mfws_draw draw = {0};
   unsigned char *raw = (unsigned char *)&draw;
   const size_t start = offsetof(struct mfws_draw, blend_state);
   fill(raw + start, offsetof(struct mfws_draw, copy_edge) - start, variant);
   draw.glass_ok = variant & 16;
   draw.glass_cm_ok = variant & 32;
   draw.vcm_ok = variant & 64;
   draw.bvcm_ok = variant & 128;
   draw.texfn = variant % (MFWS_TF_CM4 + 1);
   draw.copy_edge = variant % 5;
   draw.blur_taps = variant % 75;
   if (draw.blur_taps > 9)
      draw.blur_taps += 91;

   float payload[2][MFWS_CPROG_FLOATS];
   for (int t = 0; t < 2; ++t) {
      if (!stages.used[t])
         continue;
      struct mfws_surface *s = &draw.tex[t];
      s->width = dimensions[((variant >> 4) + t) % 8];
      s->height = dimensions[((variant >> 4) + t + 3) % 8];
      s->normalized = variant & (128 >> t);
      s->next_mix = mix[(variant + t) % 6];
      s->next_width = 32 + t;
      s->next_height = 17 + t;
      s->next_pitch = 0x80000100u + t;
      s->next_offset = 0xffff0010u + t;
      s->c_width = (s->width + 1) / 2;
      s->c_height = (s->height + 1) / 2;
      fill(s->ycc, sizeof(s->ycc), t * 23 + variant);
      if (programs & (1 << t)) {
         fill(payload[t], sizeof(payload[t]), t * 41 + variant);
         s->cparams = payload[t];
      }
   }

   /* A fourth block guards the end even with two color programs. */
   struct draw_params expected[4], actual[4];
   memset(expected, 0xa5 ^ variant, sizeof(expected));
   memcpy(actual, expected, sizeof(actual));
   reference_params(expected, &draw, stages, cp_key, sb, mask, pitch, alpha_off, alpha_pitch);
   write_params(actual, bytes, &draw, &stages, cp_key, sb, mask, pitch, alpha_off, alpha_pitch);
   compare(expected, actual, sizeof(actual), op, fmt, variant);
   if (op == MFWS_OP_BLUR) {
      reference_crop(expected, variant, 0, 3 + variant, 17);
      pectin_blur_crop(actual, variant, 0, 3 + variant, 17);
      compare(expected, actual, sizeof(actual), op, fmt, variant);
   }
}

/* Unused matrix elements and program slots need not be initialized. */
static void
check_partial(void)
{
   struct mfws_draw draw;
   draw.glass_ok = 0;
   draw.texfn = 0;
   draw.tf[0] = 3.5f;
   draw.st[1][11] = -4.0f;
   draw.blend_state[2] = 0xfe;
   float payload[MFWS_CPROG_FLOATS];
   payload[0] = 42.0f;
   draw.tex[1] = (struct mfws_surface){.width = 7, .height = 11, .cparams = payload};
   struct stage_draw stages = {.ntex = 2, .used = {false, true}};
   const uint32_t pair[2] = {0, 64};
   struct draw_params out[2];
   memset(out, 0xcd, sizeof(out));
   write_params(out, sizeof(out), &draw, &stages, UINT64_C(1) << 52, SB_HW, 15, pair, pair, pair);
   assert(out[0].tf[0] == 3.5f && out[0].st[1][11] == -4.0f && out[0].blend[2] == 0xfe);
   assert(out[0].tex[0].fw == 0.0f && out[0].tex[1].fw == 7.0f);
   assert(memcmp(&out[1], payload, sizeof(payload[0])) == 0);
   assert(((unsigned char *)&out[1])[CPROG_BYTES] == 0xcd);
}

int
main(void)
{
   unsigned count = 0;
   for (int op = 0; op < MFWS_OP_COUNT; ++op)
      for (int fmt = MFWS_FMT_BGRA8; fmt <= MFWS_FMT_X420; ++fmt)
         for (unsigned variant = 0; variant < 256; ++variant) {
            check_params(op, fmt, variant);
            ++count;
         }
   check_partial();
   printf("PASS %u compositor draw parameter comparisons and partially written inputs\n", count);
   return 0;
}
