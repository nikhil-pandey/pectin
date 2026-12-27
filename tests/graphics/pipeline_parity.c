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

_Static_assert(MAX_PIPES == PECTIN_PIPELINE_SLOTS, "same cache capacity");
static struct pectin_pipeline_slot cache[PECTIN_PIPELINE_SLOTS];
static uint64_t expected_key;
static uint32_t expected_slot;
static bool compile_ok;
static unsigned compilations;

static bool
compile(uint32_t slot, uint64_t key, struct pectin_compile_plan plan)
{
   static const uint8_t components[3] = {2, 4, 4};
   assert(slot == expected_slot && key == expected_key);
   assert(!memcmp(plan.components, components, sizeof components));
   unsigned target = key == KEY_ONEPASS ? PECTIN_PIPE_ONEPASS
                   : KEY_XR2P(key) ? PECTIN_PIPE_XR10_2P
                   : KEY_XR10(key) ? PECTIN_PIPE_XR10
                   : KEY_BLEND(key) ? PECTIN_PIPE_BLEND : PECTIN_PIPE_COLOR;
   assert(plan.target == target);
   ++compilations;
   return compile_ok;
}

static void
compare_cache(uint64_t key, bool success)
{
   expected_key = key;
   expected_slot = MAX_PIPES;
   compile_ok = success;
   uint32_t expected = reference_cached_pipeline(key, success, &expected_slot);
   unsigned before = compilations;
   uint32_t actual = pectin_cached_pipeline(cache, key, compile);
   assert(actual == expected);
   assert(compilations == before + (expected_slot != MAX_PIPES));
   for (unsigned i = 0; i < MAX_PIPES; ++i) {
      assert(cache[i].tried == g_pipes[i].tried);
      assert(cache[i].ok == g_pipes[i].ok);
      assert(cache[i].key == g_pipes[i].key);
   }
   ++cases;
}

static void
pipeline_cache(void)
{
   /* Four keys starting in the last slot force linear probing across zero.
    * Invert the simulated result on each hit to catch retries after failure. */
   unsigned collisions = 0;
   for (uint64_t key = 0; collisions < 4; ++key) {
      if (((key * 11400714819323198485ull) >> 54) != MAX_PIPES - 1)
         continue;
      compare_cache(key, collisions & 1);
      compare_cache(key, !(collisions & 1));
      ++collisions;
   }
   for (uint64_t flags = 0; flags < 8; ++flags) {
      uint64_t key = ((flags & 3) << 25) | ((flags >> 2) << 41);
      compare_cache(key, true);
      compare_cache(key | KEY_ONEPASS, true);
   }
   /* Fill the table, then revisit hits, failures and misses after saturation. */
   for (uint64_t key = 0; key < 2 * MAX_PIPES; ++key)
      compare_cache(key, key % 5 != 1);
   for (uint64_t key = 2 * MAX_PIPES; key > 0; --key)
      compare_cache(key - 1, key % 5 == 2);
   compare_cache(UINT64_MAX, true);
   assert(compilations == MAX_PIPES);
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
   cases = 0;
   pipeline_cache();
   printf("%u pipeline cache comparisons passed\n", cases);
}
