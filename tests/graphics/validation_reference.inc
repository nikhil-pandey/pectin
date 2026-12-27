/* Validation from mfws.c at 0ba96e3, returning the original decline reasons. */
static unsigned
fmt_bpp(int fmt)
{
   /* plane 0 (MFWS_FMT_YCC_2P: Y', 1 byte) */
   return (fmt == MFWS_FMT_R8 || fmt == MFWS_FMT_YCC_2P) ? 1u : (fmt == MFWS_FMT_RG8 || mfws_fmt_is_ycc(fmt)) ? 2u
        : (fmt == MFWS_FMT_RGBA16F || fmt == MFWS_FMT_RGBA16F_RAW || fmt == MFWS_FMT_RGBA16U) ? 8u
        : fmt == MFWS_FMT_RGBA32F ? 16u : 4u;
}

/* MFWS_FMT_YCC_2P plane 1: a whole chroma plane (1 .. width x 1 .. height samples), byte pairs at even
 * offsets (a pair never straddles a 32-bit word), inside the BO (bo) or present on the CPU */
static bool
ycc2p_plane1_ok(const struct mfws_surface *s, bool bo)
{
   if (s->fmt == MFWS_FMT_X420 && ((s->pitch & 3u) || (s->alpha_pitch & 3u) ||
       (bo && (s->alpha_off & 3u)) || s->c_width > s->alpha_pitch / 4u))
      return false;
   if (!s->c_width || !s->c_height || s->c_width > s->width || s->c_height > s->height ||
       s->alpha_pitch < s->c_width * 2u || (s->alpha_pitch & 1u))
      return false;
   if (!bo)
      return s->alpha_cpu != NULL;
   return (s->alpha_off & 1u) == 0 &&
          (uint64_t)s->bo_offset + (uint64_t)s->alpha_off + (uint64_t)s->alpha_pitch * s->c_height <= s->len;
}

static const char *
reference_target(const struct mfws_draw *d, struct stage_draw n)
{
   const int ntex = n.ntex;
   const int dfmt = d->dst.fmt;
   const bool xr2p = dfmt == MFWS_FMT_XR10_2P;
   const bool xr1p = dfmt == MFWS_FMT_XR10_1P;
   const bool xr = dfmt == MFWS_FMT_XR10 || xr2p || xr1p;
   const bool f16 = dfmt == MFWS_FMT_RGBA16F;
   for (int t = 0; t < ntex; t++)
      if (n.used[t] && n.fmt[t] == MFWS_FMT_RG16U)
         return "uint-tex";
   if (n.op == MFWS_OP_COPY_CLAMP &&
       ((d->blend != MFWS_BLEND_NONE && d->blend != MFWS_BLEND_SOVER) || d->copy_edge < 0 || d->copy_edge > 4))
      return "copy-clamp-args";
   if (n.op == MFWS_OP_CS_CAP_DS && (d->blend != MFWS_BLEND_NONE || d->copy_edge < 0 || d->copy_edge > 2))
      return "cs-cap-ds-args";
   if (n.op == MFWS_OP_HDR_BACKDROP_QUARTER &&
       (!f16 || n.fmt[0] != MFWS_FMT_RGBA16F_RAW || d->blend != MFWS_BLEND_NONE ||
        (d->copy_edge != 0 && d->copy_edge != 1)))
      return "hdr-backdrop-args";
   if (n.op == MFWS_OP_CS_BLUR &&
       ((d->blend != MFWS_BLEND_NONE && d->blend != MFWS_BLEND_SOVER) ||
        !(d->blur_taps == 0 || (d->blur_taps >= 1 && d->blur_taps <= 8) ||
          (d->blur_taps >= 102 && d->blur_taps <= 164))))
      return "cs-blur-args";
   if (n.op == MFWS_OP_SDF_OUT && (!f16 || (d->blend != MFWS_BLEND_NONE && d->blend != MFWS_BLEND_SDFU)))
      return "sdf-out-target";
   if (d->blend == MFWS_BLEND_SDFU && n.op != MFWS_OP_SDF_OUT)
      return "sdfu-op";
   const bool hdr10 = dfmt == MFWS_FMT_BGR10A2;
   if (hdr10 && (n.op != MFWS_OP_COPY_CLAMP || d->blend != MFWS_BLEND_NONE))
      return "hdr10-op";
   const uint32_t dbpp = f16 ? 8u : 4u;
   if (!d->dst.handle || !d->dst.va || (dfmt != MFWS_FMT_BGRA8 && dfmt != MFWS_FMT_RGBA8 && !xr && !f16 && !hdr10) ||
       d->dst.bpp == 1 || d->dst.width > 8192 || d->dst.height > 8192 || d->dst.pitch < d->dst.width * dbpp ||
       (d->dst.bo_offset & 3u) != 0 ||
       (uint64_t)d->dst.bo_offset + (uint64_t)d->dst.pitch * d->dst.height > d->dst.len ||
       (xr2p && (d->dst.alpha_pitch < d->dst.width ||
                 (uint64_t)d->dst.bo_offset + (uint64_t)d->dst.alpha_off +
                 (uint64_t)d->dst.alpha_pitch * d->dst.height > d->dst.len)))
      return "dst-bounds";
   return NULL;
}

static const char *
reference_texture(const struct mfws_draw *d, struct stage_draw n, int t)
{
   const struct mfws_surface *ts = &d->tex[t];
   if (n.op == MFWS_OP_VBLUR && t == 0) {
      if (n.fmt[t] != MFWS_FMT_RGBA32F || ts->width < 2 || ts->height < 2)
         return "vblur-sat";
   } else {
      if (n.fmt[t] < MFWS_FMT_BGRA8 || n.fmt[t] > MFWS_FMT_X420 || n.fmt[t] == MFWS_FMT_RGBA32F)
         return "tex-fmt";
      /* Y'CbCr textures are converted only by sample() (the QuartzCore stage inputs); the blur, copy,
       * SDF and glass passes fetch raw texels and must not see them */
      if (mfws_fmt_is_ycc(n.fmt[t]) &&
          !(n.op == MFWS_OP_IMG || n.op == MFWS_OP_MUA || n.op == MFWS_OP_M1A || n.op == MFWS_OP_SHADOW ||
            n.op == MFWS_OP_PNC || n.op == MFWS_OP_BDS || n.op == MFWS_OP_BVC || n.op == MFWS_OP_VCM ||
            n.op == MFWS_OP_LRP || n.op == MFWS_OP_ADD || n.op == MFWS_OP_SPL || n.op == MFWS_OP_S1A))
         return "ycc-op";
   }
   if (!ts->width || !ts->height || ts->pitch < ts->width * fmt_bpp(n.fmt[t]))
      return "tex-dims";
   if (ts->handle) {
      if (!ts->va || (ts->bo_offset & 3u) != 0 ||
          (uint64_t)ts->bo_offset + (uint64_t)ts->pitch * ts->height > ts->len)
         return "tex-bo-bounds";
      if (n.fmt[t] == MFWS_FMT_XR10_2P) {
         if (ts->alpha_pitch < ts->width ||
             (uint64_t)ts->bo_offset + (uint64_t)ts->alpha_off + (uint64_t)ts->alpha_pitch * ts->height > ts->len)
            return "xr10-2p-bo-bounds";
      }
      if (mfws_fmt_ycc_planes(n.fmt[t]) && !ycc2p_plane1_ok(ts, true))
         return "ycc-2p-bo-bounds";
      if (ts->handle == d->dst.handle)
         return "tex-alias-dst"; /* sampling the target being drawn */
      if (ts->next_mix > 0.0f &&
          (!ts->normalized || !ts->linear || mfws_fmt_has_plane1(n.fmt[t]) || !ts->next_width || !ts->next_height ||
           ts->next_pitch < ts->next_width * fmt_bpp(n.fmt[t]) || (ts->next_offset & 3u) != 0 ||
           (uint64_t)ts->bo_offset + ts->next_offset + (uint64_t)ts->next_pitch * ts->next_height > ts->len))
         return "tex-level-bounds";
   } else {
      if (!ts->cpu || (uint64_t)ts->pitch * ts->height > ts->len || ts->next_mix > 0.0f)
         return "tex-cpu-bounds";
      if (n.fmt[t] == MFWS_FMT_XR10_2P && (!ts->alpha_cpu || ts->alpha_pitch < ts->width))
         return "xr10-2p-cpu";
      if (mfws_fmt_ycc_planes(n.fmt[t]) && !ycc2p_plane1_ok(ts, false))
         return "ycc-2p-cpu";
   }
   return NULL;
}

/* Display eligibility and clear geometry from mfws.c at f1935f6. */
static bool reference_pair(const struct mfws_surface *src, const struct mfws_surface *bgra)
{
   const bool ok = bgra->handle && (src->fmt == MFWS_FMT_RGBA16F || src->fmt == MFWS_FMT_BGRA8) && bgra->fmt == MFWS_FMT_BGRA8 && bgra->bpp == 4 &&
                   bgra->width == src->width && bgra->height == src->height && bgra->handle != src->handle &&
                   (uint64_t)bgra->bo_offset + (uint64_t)bgra->pitch * bgra->height <= bgra->len;
   return ok;
}

static bool reference_tiles(const struct mfws_surface *src, const struct mfws_surface *bgra, int n)
{
   if (n <= 0 || n > 96 || src->fmt != MFWS_FMT_BGRA8 ||
       bgra->fmt != MFWS_FMT_BGRA8 || src->width != bgra->width || src->height != bgra->height ||
       !src->handle || !bgra->handle || src->handle == bgra->handle)
      return 0;
   return true;
}

static void reference_copy(float *o)
{
   enum { VERTEX_STRIDE = 40 };
   memset(o, 0, 6 * VERTEX_STRIDE);
   static const float xy[6][2] = { { -1, 1 }, { 1, 1 }, { -1, -1 }, { 1, 1 }, { 1, -1 }, { -1, -1 } };
   for (int i = 0; i < 6; i++)
      memcpy(o + i * (VERTEX_STRIDE / 4), xy[i], sizeof(xy[i]));
}

static int reference_clear(const struct mfws_surface *dst, const float rgba[4], float result[4], struct mfws_vertex *vertices)
{
   if (!dst->width || !dst->height) return 0;
   float c[4];
   for (int i = 0; i < 4; i++)
      c[i] = rgba[i] < 0.0f ? 0.0f : (rgba[i] > 1.0f ? 1.0f : rgba[i]);
   memcpy(result, c, sizeof(c));
   const int dfmt = dst->fmt;
   const bool f16_zero = dfmt == MFWS_FMT_RGBA16F && c[0] == 0.0f && c[1] == 0.0f && c[2] == 0.0f && c[3] == 0.0f;
   const bool all_zero = c[0] == 0.0f && c[1] == 0.0f && c[2] == 0.0f && c[3] == 0.0f;
   if (dfmt == MFWS_FMT_RG16U && !all_zero)
      return 0; /* only zero clears for unsigned integer targets */
   const bool can_hw_clear = dfmt == MFWS_FMT_BGRA8 || dfmt == MFWS_FMT_RGBA8 || f16_zero ||
                             dfmt == MFWS_FMT_RG16U || dfmt == MFWS_FMT_BGR10A2;
   const uint32_t dbpp = dfmt == MFWS_FMT_RGBA16F ? 8u : 4u;
   if (can_hw_clear && dst->handle && dst->va && dst->bpp != 1 && dst->width <= 8192 && dst->height <= 8192 &&
       dst->pitch >= dst->width * dbpp && (dst->bo_offset & 3u) == 0 &&
       (uint64_t)dst->bo_offset + (uint64_t)dst->pitch * dst->height <= dst->len) {
      return PECTIN_CLEAR_HW;
   }
   const float w = (float)dst->width, h = (float)dst->height;
   const struct mfws_vertex v[6] = {
      { 0.0f, 0.0f, 0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { w,    0.0f, 0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { 0.0f, h,    0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { w,    0.0f, 0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { w,    h,    0, 0, 0, 0, c[0], c[1], c[2], c[3] },
      { 0.0f, h,    0, 0, 0, 0, c[0], c[1], c[2], c[3] },
   };
   memcpy(vertices, v, sizeof(v));
   return PECTIN_CLEAR_DRAW;
}
