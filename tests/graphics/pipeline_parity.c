#include "stage.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static bool trim_off, filter_off;
static bool mfws_off(const char *name)
{
   return !strcmp(name, "copytrim") ? trim_off : filter_off;
}

#include "pipeline_reference.inc"
#include "pipeline.h"

static uint32_t programs[31];
static unsigned cases;

static void compare(struct mfws_draw *d, struct stage_draw n, int hw, int sb)
{
   uint64_t base, extended;
   uint32_t blocks, actual;
   reference_pipeline(d, n, hw, sb, &base, &extended, &blocks);
   assert(pipeline_key(d, &n, hw, sb) == base);
   assert(texture_keys(programs, d, &n, &actual) == extended);
   assert(actual == blocks);
   assert(!memcmp(programs, g_cprogs, sizeof programs));
   ++cases;
}

int main(void)
{
   static const float params[256];
   struct stage_draw n = {.ntex = 2, .used = {true, true}};
   struct mfws_draw d = {0};
   for (int t = 0; t < 2; ++t)
      d.tex[t] = (struct mfws_surface){.width = 8, .height = 4, .c_width = 4, .c_height = 3,
                                      .pitch = 16, .cparams = params, .linear = 1};
   for (int i = 0; i < 48; ++i) {
      d.tex[0].cprog = 1 + i % 6 + ((i / 6) << 5);
      d.tex[1].cprog = i % 2 ? 1 : 31;
      d.tex[1].cclamp = 1;
      compare(&d, n, 0, 0);
   }
   assert(g_ncprogs == 31);
   for (int op = 0; op <= MFWS_OP_HDR_BACKDROP_QUARTER; ++op) {
      n.op = op;
      for (int f = 0; f < 16; ++f) {
         n.fmt[0] = f;
         n.fmt[1] = 15 - f;
         for (int i = 0; i < 256; ++i) {
            n.in[0] = i % 25;
            n.in[1] = (i / 3) % 25;
            n.used[0] = i & 1;
            n.used[1] = i & 2;
            n.ntex = n.used[1] ? 2 : n.used[0];
            d.dst.fmt = i % 17;
            d.texfn = i % 9;
            d.blur_taps = i % 111;
            d.blur_sym = i % 3;
            d.blur_div_a = i & 1;
            d.vb[2] = i % 4;
            d.vb[9 + i % 3] = (i % 5) - 2;
            d.copy_edge = i % 16;
            d.copy_rc[2] = i & 32 ? 6 : 7;
            d.copy_rc[3] = 3;
            d.glass_cm_ok = i & 1;
            d.glass_mlc = (i % 3) - 1;
            trim_off = i & 64;
            filter_off = i & 128;
            for (int t = 0; t < 2; ++t) {
               struct mfws_surface *s = &d.tex[t];
               s->cprog = (i + t) % 8;
               s->cparams = i & 16 ? NULL : params;
               s->cclamp = i & 8;
               s->linear = i & (4 << t);
               s->next_mix = (i + t) % 3 - 1;
               s->pitch = 16 + ((i >> 5) & 1);
               s->c_height = i & 64 ? 2 : 3;
               s->ycc[1] = i % 7 == 0;
            }
            compare(&d, n, i & 1, i % 10);
         }
      }
   }
   printf("%u pipeline comparisons passed\n", cases);
}
