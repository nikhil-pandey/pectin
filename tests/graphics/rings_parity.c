#include "rings.h"
#include <assert.h>
#include <stdio.h>
#include "rings_reference.inc"

#define COUNT(a) (sizeof(a) / sizeof((a)[0]))
static const uint32_t needs[] = {0, 1, 1024, 10240, 10241, UPLOAD_SM_CUTOFF, UPLOAD_SM_CUTOFF + 1,
                                 UPLOAD_SM_SIZE, UPLOAD_SM_SIZE + 1, UPLOAD_LG_SIZE - 1, UPLOAD_LG_SIZE};

static void check_reservations(struct pectin_usage used)
{
   for (unsigned i = 0; i < COUNT(needs); ++i) {
      for (unsigned k = 0; k < 2; ++k) {
         struct pectin_placement want = placement(used, needs[i], k);
         struct pectin_placement got = pectin_upload_placement(used, needs[i], k);
         assert(got.valid == want.valid);
         if (want.valid)
            assert(got.large == want.large && got.compact == want.compact && got.offset == want.offset);
      }
      for (unsigned j = 0; j < COUNT(needs); ++j) {
         const uint32_t bytes[] = {needs[i], needs[j]};
         for (unsigned hits = 0; hits < 4; ++hits) {
            struct pectin_reservation r = {0};
            uint32_t small = 0, large = 0, total = 0;
            for (int t = 0; t < 2; ++t) {
               bool hit = hits & (1u << t);
               r = pectin_reserve(r, bytes[t], hit);
               total += bytes[t];
               if (hit) continue;
               if (bytes[t] > UPLOAD_SM_CUTOFF) large += bytes[t];
               else small += bytes[t];
            }
            assert(r.small == small && r.large == large && r.total == total);
            assert(pectin_ring_fits(r) == (small <= UPLOAD_SM_SIZE && large <= UPLOAD_LG_SIZE));
            assert(pectin_pack_small(r, used.small) == (total <= UPLOAD_SM_SIZE - used.small));
            for (unsigned foreign = 38; foreign <= 39; ++foreign) {
               bool full = used.vertex + 120 > VB_SIZE || used.params + PARAM_STRIDE > PARAM_SIZE ||
                           used.small + small > UPLOAD_SM_SIZE || used.large + large > UPLOAD_LG_SIZE ||
                           foreign + 2 > MAX_FOREIGN;
               assert(pectin_rings_full(used, r, 120, PARAM_STRIDE, foreign) == full);
            }
         }
      }
   }
}

int main(void)
{
   const uint32_t vertices[] = {0, 1928, 1929, 2048, VB_SIZE - 120, VB_SIZE};
   const uint32_t params[] = {0, 1024, 2048, 3072, 4096, PARAM_SIZE - 1024, PARAM_SIZE};
   const uint32_t small[] = {0, 1, 10239, 10240, 10241, UPLOAD_SM_SIZE - 1, UPLOAD_SM_SIZE};
   const uint32_t large[] = {0, UPLOAD_LG_SIZE / 2, UPLOAD_LG_SIZE - 1, UPLOAD_LG_SIZE};
   unsigned cases = 0;
   for (unsigned i = 0; i < COUNT(vertices); ++i)
      for (unsigned j = 0; j < COUNT(params); ++j)
         for (unsigned k = 0; k < COUNT(small); ++k)
            for (unsigned l = 0; l < COUNT(large); ++l) {
               struct pectin_usage used = {vertices[i], params[j], small[k], large[l]};
               assert(pectin_compact_used(used) == compact_used(used));
               for (unsigned bytes = 1024; bytes <= 3072; bytes += 1024) {
                  struct pectin_streams plan = pectin_draw_streams(used, 120, bytes);
                  bool compact = used.params + bytes <= COMPACT_UPLOAD - COMPACT_PARAMS;
                  assert(plan.vertex_compact == (used.vertex + 120 <= COMPACT_PARAMS));
                  assert(plan.params_compact == compact);
                  assert(plan.param_offset == used.params + (compact ? COMPACT_PARAMS : 0));
               }
               check_reservations(used);
               ++cases;
            }
   for (uint64_t boundary = 0; boundary <= BIG_CACHE_MAX; boundary += 4 << 20)
      for (int delta = -1; delta <= 1; ++delta)
         assert(pectin_cache_capacity(boundary + delta) == capacity(boundary + delta));
   printf("PASS %u draw ring states\n", cases);
}
