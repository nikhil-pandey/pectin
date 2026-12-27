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

int main(void)
{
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
