#include "picture.h"
#include <assert.h>
#include <stdio.h>
#include "picture_reference.inc"

int main(void)
{
   assert(pectin_picture_start(0, 512, 512) == 1);
   assert(pectin_picture_start(0, 512, 513) == 0);
   assert(pectin_picture_start(1, 1, 1) == 0);
   assert(pectin_picture_start(0, UINT32_MAX, UINT32_MAX) == 0);
   for (unsigned i = 0; i < 64; ++i) {
      const bool clear = i & 1, failed = i & 2, big = i & 4, staged = i & 8, plane = i & 16, clean = i & 32;
      const unsigned hash = i & 4, parts = i & 8, before = i & 16, after = i & 32;
      assert(pectin_picture_eligible(hash, clear, parts, failed, before, after) ==
             !(!hash || !clear || parts || failed || !before || !after));
      assert(pectin_picture_source(big, staged, plane, clean) == !(big || (staged ? plane : !clean)));
   }
   struct drawn expected[256] = {0}, actual[256] = {0};
   for (unsigned i = 0; i < 4096; ++i) {
      uint32_t handle = i / 8 + 1;
      uint64_t hash = i / 8 + 1, before = i + 1, after = i + 2;
      if (i % 8 == 2) before++;
      if (i % 8 == 4) hash++;
      if (i % 8 == 6) handle += 256;
      bool same = pectin_picture_record(actual, handle, hash, before, after);
      assert(same == reference_record(expected, handle, hash, before, after));
      assert(same == (i % 8 == 1 || i % 8 == 3));
      for (unsigned k = 0; k < 256; ++k)
         assert(actual[k].handle == expected[k].handle && actual[k].hash == expected[k].hash &&
                actual[k].gen == expected[k].gen);
   }
   puts("PASS picture eligibility and generation history");
}
