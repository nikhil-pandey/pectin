/* Native mfws.c upload routines at ca71b5d, for differential tests only. */
static unsigned
fmt_bpp(int fmt)
{
   /* plane 0 (MFWS_FMT_YCC_2P: Y', 1 byte) */
   return (fmt == MFWS_FMT_R8 || fmt == MFWS_FMT_YCC_2P) ? 1u : (fmt == MFWS_FMT_RG8 || mfws_fmt_is_ycc(fmt)) ? 2u
        : (fmt == MFWS_FMT_RGBA16F || fmt == MFWS_FMT_RGBA16F_RAW || fmt == MFWS_FMT_RGBA16U) ? 8u
        : fmt == MFWS_FMT_RGBA32F ? 16u : 4u;
}

static uint32_t
upload_compact_pitch(uint32_t width, int fmt)
{
   return (width * fmt_bpp(fmt) + 3u) & ~3u;
}

/* plane 1 of a mfws_fmt_has_plane1 format: rows and bytes per row (XR10_2P: A8 at the surface's size;
 * YCC_2P: Cb Cr pairs, c_width x c_height) */
static uint32_t
plane1_rows(const struct mfws_surface *s, int fmt)
{
   return mfws_fmt_ycc_planes(fmt) ? s->c_height : s->height;
}
static uint32_t
plane1_row_bytes(const struct mfws_surface *s, int fmt)
{
   return mfws_fmt_ycc_planes(fmt) ? s->c_width * (fmt == MFWS_FMT_X420 ? 4u : 2u) : s->width;
}

static uint64_t
upload_bytes_need(const struct mfws_surface *s, int fmt, uint32_t *out_pitch, uint32_t *out_aoff, uint32_t *out_apitch)
{
   if (s->width > (BIG_CACHE_MAX / fmt_bpp(fmt))) return 0;
   const uint32_t p0_pitch = upload_compact_pitch(s->width, fmt);
   const uint64_t p0_bytes = (uint64_t)p0_pitch * s->height;
   uint32_t aoff = 0, apitch = 0;
   if (p0_bytes > BIG_CACHE_MAX) return 0;
   uint64_t total = p0_bytes;
   if (mfws_fmt_has_plane1(fmt)) {
      aoff = (uint32_t)((p0_bytes + 15u) & ~15u);
      apitch = (plane1_row_bytes(s, fmt) + 3u) & ~3u;
      total = (uint64_t)aoff + (uint64_t)apitch * plane1_rows(s, fmt);
   }
   if (out_pitch) *out_pitch = p0_pitch;
   if (out_aoff) *out_aoff = aoff;
   if (out_apitch) *out_apitch = apitch;
   return total > BIG_CACHE_MAX ? 0 : (total + 15u) & ~15u;
}

static void
copy_surface_planes(uint8_t *dst, const struct mfws_surface *s, int fmt, uint32_t dst_pitch, uint32_t aoff,
                    uint32_t apitch)
{
   const uint32_t row_bytes = s->width * fmt_bpp(fmt);
   const uint8_t *src = (const uint8_t *)s->cpu;
   if (dst_pitch == s->pitch) {
      memcpy(dst, src, (size_t)dst_pitch * s->height);
   } else {
      for (uint32_t y = 0; y < s->height; y++)
         memcpy(dst + (size_t)y * dst_pitch, src + (size_t)y * s->pitch, row_bytes);
   }
   if (mfws_fmt_has_plane1(fmt) && s->alpha_cpu) {
      uint8_t *adst = dst + aoff;
      const uint8_t *asrc = (const uint8_t *)s->alpha_cpu;
      const uint32_t rows = plane1_rows(s, fmt);
      if (apitch == s->alpha_pitch) {
         memcpy(adst, asrc, (size_t)apitch * rows);
      } else {
         for (uint32_t y = 0; y < rows; y++)
            memcpy(adst + (size_t)y * apitch, asrc + (size_t)y * s->alpha_pitch, plane1_row_bytes(s, fmt));
      }
   }
}

static bool
same_rows(const uint8_t *packed, uint32_t stride, const uint8_t *source, uint32_t pitch,
          uint32_t bytes, uint32_t height)
{
   if (stride == bytes && pitch == bytes)
      return !memcmp(packed, source, (size_t)bytes * height);
   for (size_t row = 0; row < height; ++row)
      if (memcmp(packed + row * stride, source + row * pitch, bytes)) return false;
   return true;
}
