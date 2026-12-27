/* Original mfcs.c at 3c9b1d9. The caller supplies the block height and V3D
 * geometry. Attachment setup records the surface arguments in place of GPU
 * allocation, preserving the validation and diagnostics in their original order. */
static enum mf_format
rp_zs_format(uint32_t depth_fmt, uint32_t stencil_fmt)
{
   if (depth_fmt == 250)
      return MF_FORMAT_D16;
   if (depth_fmt == 252 || depth_fmt == 260)
      return MF_FORMAT_D32F;
   (void)stencil_fmt;
   return MF_FORMAT_D24S8;   /* Depth24Unorm_Stencil8, Stencil8 */
}

/* Depth32Float_Stencil8 has no packed V3D load/store format. Within
 * each driver-owned image the first half holds D32F rows and the second
 * holds UIF S8. Raster S8 loads can stall on a narrow final tile. Keep
 * both halves 64-byte aligned and fit a full UIF block row even at 1x1. */
static uint32_t
reference_zs_pitch(uint32_t width, uint32_t height)
{
   if (!width || !height)
      return 0;
   const uint32_t size = mf_surface_uif_size_fmt(width, height, MF_FORMAT_S8);
   const uint32_t row = (size + height - 1) / height;
   return 2 * (((row > width * 4 ? row : width * 4) + 63) & ~63u);
}

/* Raster S8 loads and stores fail in passes with a narrow last tile: wrong
 * pixels or a render-list timeout. Stencil8 is UIF S8 as well. The pitch is
 * wide enough that 'height' rows hold the padded image. */
static uint32_t
reference_s8_pitch(uint32_t width, uint32_t height)
{
   if (!width || !height)
      return 0;
   const uint32_t size = mf_surface_uif_size_fmt(width, height, MF_FORMAT_S8);
   const uint32_t row = (size + height - 1) / height;
   return ((row > width ? row : width) + 63) & ~63u;
}

static void
reference_bind_depth_plane(struct mfcs_texture *tex)
{
   /* Each mip starts with D32F. Preserve its offset past all preceding
    * planes. Array slices need a separate image stride to skip stencil. */
   if (tex->pixel_format != 260 || !tex->owned_bo || tex->kind != MFCS_TEX_2D || tex->layers > 1 ||
       tex->levels > MFCS_MAX_LEVELS)
      return;
   tex->pixel_format = 252;
   tex->pitch /= 2;
   for (unsigned l = 0; l < tex->levels; ++l)
      tex->level_pitch[l] /= 2;
}

static void
reference_bind_stencil_plane(struct mfcs_texture *tex, int combined)
{
   if (tex->kind != MFCS_TEX_2D && tex->kind != MFCS_TEX_2D_MS) {
      tex->handle = 0;
      return;
   }
   if (combined)
      tex->offset += tex->pitch * tex->height * (tex->kind == MFCS_TEX_2D_MS ? 2 : 1) / 2;
   tex->pixel_format = 253;
   tex->levels = 1;
}

static uint32_t
reference_span(const struct mfcs_texture *bt, uint32_t side)
{
   const uint32_t ly0 = bt->layers > 1 ? bt->layers : 1;
   /* a 4x multisample texture has twice as many rows as pixels (V3D's sample layout) */
   uint32_t span = bt->pitch * ((bt->height + side - 1) / side) * ly0 * (bt->kind == MFCS_TEX_2D_MS ? 2 : 1);
   const uint32_t lvls = bt->levels > 1 ? (bt->levels < MFCS_MAX_LEVELS ? bt->levels : MFCS_MAX_LEVELS) : 1;
   for (uint32_t l = 1; l < lvls; l++) {
      const uint32_t lh = bt->height >> l ? bt->height >> l : 1;
      const uint32_t ly = bt->kind == MFCS_TEX_3D ? (ly0 >> l ? ly0 >> l : 1) : ly0;
      if (bt->level_offset[l] >= bt->offset) {
         uint32_t end = (bt->level_offset[l] - bt->offset) + bt->level_pitch[l] * ((lh + side - 1) / side) * ly;
         if (end > span)
            span = end;
      }
   }
   return span;
}

static struct pectin_pass_target
reference_zs(const struct pectin_pass *ps, const struct mfrp_attachment *a, bool stencil, char *err, size_t err_size)
{
   if (!a->pixel_format || (a->load != 1 && !a->store))
      return (struct pectin_pass_target){ .status = PECTIN_PASS_UNUSED };
   const char *name = stencil ? "stencil" : "depth";
   const bool combined = a->pixel_format == 260;
   const enum mf_format fmt = stencil ? MF_FORMAT_S8 : a->pixel_format == 250 ? MF_FORMAT_D16 : MF_FORMAT_D32F;
   if (!combined && a->pixel_format != (stencil ? 253 : fmt == MF_FORMAT_D16 ? 250 : 252)) {
      snprintf(err, err_size, "%s attachment format %u does not support load/store", name, a->pixel_format);
      return (struct pectin_pass_target){ .status = PECTIN_PASS_ZS_FORMAT };
   }
   const unsigned f = ps->samples == 4 ? 2 : 1;
   const uint32_t pitch = combined ? a->pitch / 2 : a->pitch;
   const uint64_t image = (uint64_t)a->pitch * a->height * f;
   const uint64_t end = a->offset + image + (uint64_t)(ps->layers - 1) * a->layer_stride;
   if (!a->handle || !a->va || a->width < ps->width || a->height < ps->height ||
       a->offset % 16 || pitch % 16 ||
       (combined && (a->pitch % 128 || a->offset % 64 || a->layer_stride % 64 ||
                     a->pitch < reference_zs_pitch(a->width * f, a->height * f))) ||
       (stencil && !combined &&
        (a->offset % 64 || a->layer_stride % 64 || a->pitch < reference_s8_pitch(a->width * f, a->height * f))) ||
       pitch < (uint64_t)f * a->width * mf_format_cpp(combined ? MF_FORMAT_D32F : fmt) ||
       end > UINT32_MAX || end > (uint64_t)UINT32_MAX + 1 - a->va ||
       (ps->layers > 1 && (a->layer_stride % 16 || a->layer_stride < image))) {
      snprintf(err, err_size, "%s attachment has invalid GPU memory or layout", name);
      return (struct pectin_pass_target){ .status = PECTIN_PASS_ZS_MEMORY };
   }
   return (struct pectin_pass_target){
      .bytes = (uint32_t)end, .format = fmt, .pitch = pitch,
      .offset = a->offset + (stencil && combined ? image / 2 : 0),
      .width = stencil ? a->width * f : a->width, .height = stencil ? a->height * f : a->height,
      .load = a->load == 1, .store = a->store != 0, .layer_stride = a->layer_stride,
   };
}

static struct pectin_pass_target
reference_color(const struct pectin_pass *ps, const struct mfrp_attachment *a, uint32_t i,
                char *err, size_t err_size)
{
   const uint32_t samples = ps->samples, layers = ps->layers, sf = samples == 4 ? 2 : 1;
   if (!a->pixel_format)
      return (struct pectin_pass_target){ .status = PECTIN_PASS_UNUSED };
   const uint8_t f = reference_target(a->pixel_format);
   const bool ok = f != UINT8_MAX;
   if (f == MF_FORMAT_BGR10_XR && (i || samples != 1)) {
      snprintf(err, err_size, "BGR10_XR requires single-sample colour 0");
      return (struct pectin_pass_target){ .status = PECTIN_PASS_XR };
   }
   if (!ok || !a->handle || !a->va) {
      snprintf(err, err_size, ok ? "colour attachment %u has no GPU memory"
                                 : "colour attachment %u: pixel format %u is not supported", i, a->pixel_format);
      return (struct pectin_pass_target){ .status = ok ? PECTIN_PASS_NO_MEMORY : PECTIN_PASS_UNSUPPORTED };
   }
   const uint32_t cpp = mf_format_cpp(f);
   if (a->pitch % 16 || a->offset % 16 || a->pitch < sf * a->width * cpp) {
      snprintf(err, err_size, "colour attachment %u is misaligned for the tile buffer (offset %u, pitch %u)", i,
               a->offset, a->pitch);
      return (struct pectin_pass_target){ .status = PECTIN_PASS_ALIGNMENT };
   }
   if (layers > 1 && (a->layer_stride % 16 || a->layer_stride < a->pitch * a->height)) {
      snprintf(err, err_size, "colour attachment %u: slices %u bytes apart, misaligned for the tile buffer", i,
               a->layer_stride);
      return (struct pectin_pass_target){ .status = PECTIN_PASS_LAYER_STRIDE };
   }
   return (struct pectin_pass_target){
      .bytes = a->pitch * a->height * sf + (layers - 1) * (layers > 1 ? a->layer_stride : 0),
      .layer_stride = layers > 1 ? a->layer_stride : 0, .format = f,
      .offset = a->offset, .width = a->width, .height = a->height, .pitch = a->pitch,
      .load = a->load == 1 ? MF_LOAD_LOAD : a->load == 2 ? MF_LOAD_CLEAR : MF_LOAD_DONT_CARE,
      .store = a->store != 0,
   };
}

static struct pectin_pass_target
reference_resolve(const struct pectin_pass *ps, const struct mfrp_attachment *a, uint32_t i,
                  uint8_t f, char *err, size_t err_size)
{
   const uint32_t samples = ps->samples, cpp = mf_format_cpp(f);
   if (a->resolve_handle) {
      if (samples != 4) {
         snprintf(err, err_size, "colour attachment %u: a resolve texture for a single-sampled attachment", i);
         return (struct pectin_pass_target){ .status = PECTIN_PASS_SINGLE_SAMPLE_RESOLVE };
      }
      if (!mf_format_tlb_resolvable(f)) {
         snprintf(err, err_size, "colour attachment %u: pixel format %u cannot be resolved (V3D's tile buffer "
                  "averages 8-bit and 16-bit float formats only)", i, a->pixel_format);
         return (struct pectin_pass_target){ .status = PECTIN_PASS_UNRESOLVABLE };
      }
      if (!a->resolve_va || a->resolve_pitch % 16 || a->resolve_offset % 16 || a->resolve_pitch < a->width * cpp) {
         snprintf(err, err_size, "colour attachment %u: resolve texture misaligned for the tile buffer (offset %u, "
                  "pitch %u)", i, a->resolve_offset, a->resolve_pitch);
         return (struct pectin_pass_target){ .status = PECTIN_PASS_RESOLVE_ALIGNMENT };
      }
      return (struct pectin_pass_target){
         .bytes = a->resolve_pitch * a->height, .format = f,
         .offset = a->resolve_offset, .width = a->width, .height = a->height, .pitch = a->resolve_pitch,
         .store = a->resolve != 0,
      };
   } else if (a->resolve) {
      snprintf(err, err_size, "colour attachment %u: multisample resolve without a resolve texture", i);
      return (struct pectin_pass_target){ .status = PECTIN_PASS_MISSING_RESOLVE };
   }
   return (struct pectin_pass_target){ .status = PECTIN_PASS_UNUSED };
}
