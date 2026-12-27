#include "upload.h"
#include <assert.h>
#include <string.h>

#define BIG_CACHE_MAX (64u << 20)
#define plane1_rows reference_rows
#define plane1_row_bytes reference_bytes
#define upload_bytes_need reference_size
#define copy_surface_planes reference_copy
#include "upload_reference.inc"
#undef plane1_rows
#undef plane1_row_bytes
#undef upload_bytes_need
#undef copy_surface_planes

static void
check_layout(struct mfws_surface s, int fmt)
{
   uint32_t p = 1, a = 2, q = 3, rp = 1, ra = 2, rq = 3;
   uint64_t expected = reference_size(&s, fmt, &rp, &ra, &rq);
   assert(upload_bytes_need(&s, fmt, &p, &a, &q) == expected);
   assert(upload_bytes_need(&s, fmt, NULL, NULL, NULL) == expected);
   assert(p == rp && a == ra && q == rq);
   assert(plane1_row_bytes(&s, fmt) == reference_bytes(&s, fmt));
   assert(plane1_rows(&s, fmt) == reference_rows(&s, fmt));
}

static void
check_rows(uint8_t *dst, uint32_t stride, uint8_t *src, uint32_t pitch, uint32_t bytes, uint32_t height)
{
   assert(pectin_same_rows(dst, stride, src, pitch, bytes, height));
   if (pitch > bytes) {
      src[bytes] ^= 1;
      assert(pectin_same_rows(dst, stride, src, pitch, bytes, height));
   }
   src[(height - 1) * pitch + bytes - 1] ^= 1;
   assert(!same_rows(dst, stride, src, pitch, bytes, height));
   assert(!pectin_same_rows(dst, stride, src, pitch, bytes, height));
}

static void
check_copy(struct mfws_surface s, int fmt, unsigned flags)
{
   uint8_t src[4096], second[4096], expected[4096], actual[4096];
   for (unsigned i = 0; i < sizeof(src); ++i) {
      src[i] = i * 37;
      second[i] = i * 13;
   }
   uint32_t pitch, offset, second_pitch;
   uint64_t size = reference_size(&s, fmt, &pitch, &offset, &second_pitch);
   assert(size && size <= sizeof(actual));
   s.cpu = src;
   s.alpha_cpu = flags & 4 ? NULL : second;
   s.pitch = pitch + (flags & 1 ? 8 : 0);
   s.alpha_pitch = second_pitch + (flags & 2 ? 4 : 0);
   memset(expected, 0xab, sizeof(expected));
   memset(actual, 0xab, sizeof(actual));
   reference_copy(expected, &s, fmt, pitch, offset, second_pitch);
   copy_surface_planes(actual, &s, fmt, pitch, offset, second_pitch);
   assert(!memcmp(expected, actual, sizeof(actual)));
   check_rows(actual, pitch, src, s.pitch, s.width * fmt_bpp(fmt), s.height);
   if (mfws_fmt_has_plane1(fmt) && s.alpha_cpu)
      check_rows(actual + offset, second_pitch, second, s.alpha_pitch, reference_bytes(&s, fmt), reference_rows(&s, fmt));
}

int main(void)
{
   for (int fmt = -1; fmt <= MFWS_FMT_RG16U + 1; ++fmt) {
      assert(pectin_fmt_bpp(fmt) == fmt_bpp(fmt));
      uint32_t limit = BIG_CACHE_MAX / fmt_bpp(fmt);
      uint32_t widths[] = {0, 1, 2, 3, 4, 7, 16, 31, limit - 1, limit, limit + 1, UINT32_MAX};
      uint32_t heights[] = {0, 1, 3, 7, UINT32_MAX};
      for (unsigned i = 0; i < sizeof(widths) / sizeof(*widths); ++i) {
         for (unsigned j = 0; j < sizeof(heights) / sizeof(*heights); ++j) {
            struct mfws_surface s = {.width = widths[i], .height = heights[j],
                                     .c_width = widths[i] / 2 + 1, .c_height = heights[j] / 2 + 1};
            check_layout(s, fmt);
            if (s.width && s.width <= 31 && s.height && s.height <= 7)
               for (unsigned flags = 0; flags < 8; ++flags)
                  check_copy(s, fmt, flags);
         }
      }
   }
}
