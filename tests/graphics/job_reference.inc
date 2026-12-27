/* Native reference from graphics/v3d/mfv3d_job.c at e167b0e.
 * Mesa 26.3.2 adaptations, see third_party/licenses/mesa.txt.
 * Only the public entry points are renamed. */
#define DIV_ROUND_UP_U(a, b) (((a) + (b) - 1) / (b))
#define ALIGN_U(a, b) (((a) + (b) - 1) / (b) * (b))

/* From v3dv_limits.h: tunables shared by all V3D implementations. */
#define V3D_UIFCFG_BANKS 8
#define V3D_UIFCFG_PAGE_SIZE 4096
#define V3D_PAGE_CACHE_SIZE (V3D_UIFCFG_PAGE_SIZE * V3D_UIFCFG_BANKS)
#define V3D_UBLOCK_SIZE 64
#define V3D_UIFBLOCK_SIZE (4 * V3D_UBLOCK_SIZE)
#define V3D_UIFBLOCK_ROW_SIZE (4 * V3D_UIFBLOCK_SIZE)
#define PAGE_UB_ROWS (V3D_UIFCFG_PAGE_SIZE / V3D_UIFBLOCK_ROW_SIZE)
#define PAGE_UB_ROWS_TIMES_1_5 ((PAGE_UB_ROWS * 3) >> 1)
#define PAGE_CACHE_UB_ROWS (V3D_PAGE_CACHE_SIZE / V3D_UIFBLOCK_ROW_SIZE)
#define PAGE_CACHE_MINUS_1_5_UB_ROWS (PAGE_CACHE_UB_ROWS - PAGE_UB_ROWS_TIMES_1_5)

/* v3dv_image.c: v3d_get_ub_pad() */
static uint32_t
uif_ub_pad(uint32_t height_px, uint32_t uif_block_h)
{
   uint32_t height_ub = height_px / uif_block_h;
   uint32_t off = height_ub % PAGE_CACHE_UB_ROWS;
   if (off == 0)
      return 0;
   if (off < PAGE_UB_ROWS_TIMES_1_5)
      return height_ub < PAGE_CACHE_UB_ROWS ? 0 : PAGE_UB_ROWS_TIMES_1_5 - off;
   if (off > PAGE_CACHE_MINUS_1_5_UB_ROWS)
      return PAGE_CACHE_UB_ROWS - off;
   return 0;
}

static bool
is_astc(enum mf_format fmt)
{
   return fmt >= MF_FORMAT_ASTC_4X4 && fmt <= MF_FORMAT_ASTC_12X12_SRGB;
}

static bool
is_bc(enum mf_format fmt)
{
   return fmt >= MF_FORMAT_BC1 && fmt <= MF_FORMAT_BC3_SRGB;
}

static bool
is_etc(enum mf_format fmt)
{
   return fmt >= MF_FORMAT_ETC2_RGB8 && fmt <= MF_FORMAT_EAC_RG11_SNORM;
}

/* Render targets whose tile buffer holds integers */
static const struct int_target {
   uint8_t cpp, image, type, bpp;
} int_targets[] = {
#define T(format, cpp, image, type, bpp) \
   [MF_FORMAT_##format] = { cpp, V3D_OUTPUT_IMAGE_FORMAT_##image, V3D_INTERNAL_TYPE_##type, V3D_INTERNAL_BPP_##bpp }
   T(R8_SINT, 1, R8I, 8I, 32),         T(RG8_UINT, 2, RG8UI, 8UI, 32),          T(RG8_SINT, 2, RG8I, 8I, 32),
   T(RGBA8_UINT, 4, RGBA8UI, 8UI, 32), T(RGBA8_SINT, 4, RGBA8I, 8I, 32),        T(R16_UINT, 2, R16UI, 16UI, 32),
   T(R16_SINT, 2, R16I, 16I, 32),      T(RG16_SINT, 4, RG16I, 16I, 32),         T(RGBA16_UINT, 8, RGBA16UI, 16UI, 64),
   T(R32_SINT, 4, R32I, 32I, 32),      T(RGBA16_SINT, 8, RGBA16I, 16I, 64),     T(RG32_UINT, 8, RG32UI, 32UI, 64),
   T(RG32_SINT, 8, RG32I, 32I, 64),    T(RGBA32_UINT, 16, RGBA32UI, 32UI, 128), T(RGBA32_SINT, 16, RGBA32I, 32I, 128),
   T(R16_UNORM, 2, R16UI, 16UI, 32),   T(RGB10A2_UINT, 4, RGB10_A2UI, 16UI, 64), T(RG16_UNORM, 4, RG16UI, 16UI, 32),
   T(R16_SNORM, 2, R16I, 16I, 32),     T(RGBA16_UNORM, 8, RGBA16UI, 16UI, 64),  T(RG16_SNORM, 4, RG16I, 16I, 32),
   T(R8_SNORM, 1, R8I, 8I, 32),        T(RGBA16_SNORM, 8, RGBA16I, 16I, 64),    T(RG8_SNORM, 2, RG8I, 8I, 32),
   T(RGBA8_SNORM, 4, RGBA8I, 8I, 32),  T(R8_UINT, 1, R8UI, 8UI, 32),            T(RG16_UINT, 4, RG16UI, 16UI, 32),
   T(R32_UINT, 4, R32UI, 32UI, 32),    T(BGR10_XR, 4, R32UI, 32UI, 32),         T(RGB9E5, 4, R32UI, 32UI, 32),
#undef T
};

static const struct int_target *
int_target(enum mf_format fmt)
{
   return fmt < ARRAY_SIZE(int_targets) && int_targets[fmt].cpp ? &int_targets[fmt] : NULL;
}

static uint32_t
format_cpp(enum mf_format fmt)
{
   if (is_astc(fmt))
      return 16;
   if (is_etc(fmt))
      return fmt <= MF_FORMAT_ETC2_RGB8A1_SRGB || fmt == MF_FORMAT_EAC_R11 || fmt == MF_FORMAT_EAC_R11_SNORM ? 8 : 16;
   if (int_target(fmt))
      return int_target(fmt)->cpp;
   switch (fmt) {
   case MF_FORMAT_S8:
   case MF_FORMAT_R8_UNORM:  return 1;
   case MF_FORMAT_D16:
   case MF_FORMAT_R16F:
   case MF_FORMAT_RGB565:
   case MF_FORMAT_RGBA4:
   case MF_FORMAT_RGB5A1:
   case MF_FORMAT_BGR5A1:
   case MF_FORMAT_RG8_UNORM: return 2;
   case MF_FORMAT_BC1:
   case MF_FORMAT_BC1_SRGB:
   case MF_FORMAT_RGBA16F:
   case MF_FORMAT_RG32F:     return 8;
   case MF_FORMAT_BC2:
   case MF_FORMAT_BC2_SRGB:
   case MF_FORMAT_BC3:
   case MF_FORMAT_BC3_SRGB:
   case MF_FORMAT_RGBA32F:   return 16;
   default:                  return 4;
   }
}

uint32_t
reference_format_cpp(enum mf_format fmt)
{
   return format_cpp(fmt);
}

/* Tile-buffer representation of a colour format (v3dvx_formats.c
 * get_internal_type_bpp_for_output_format): internal type, bpp class and
 * size in bytes. sRGB and 10-bit formats live at 16F in the tile buffer. */
static void
rt_internal(enum mf_format f, uint32_t *type, uint32_t *bpp, uint32_t *bytes)
{
   const struct int_target *t = int_target(f);
   if (t) {
      *type = t->type;
      *bpp = t->bpp;
      *bytes = 4u << (t->bpp - V3D_INTERNAL_BPP_32);
      return;
   }
   switch (f) {
   case MF_FORMAT_RGBA16F:
   case MF_FORMAT_BGR10A2_UNORM:
   case MF_FORMAT_RGB10A2_UNORM:
   case MF_FORMAT_RG11B10F:
   case MF_FORMAT_RGBA8_SRGB:
   case MF_FORMAT_BGRA8_SRGB:
      *type = V3D_INTERNAL_TYPE_16F; *bpp = V3D_INTERNAL_BPP_64; *bytes = 8; return;
   case MF_FORMAT_RG16F:
   case MF_FORMAT_R16F:
      *type = V3D_INTERNAL_TYPE_16F; *bpp = V3D_INTERNAL_BPP_32; *bytes = 4; return;
   case MF_FORMAT_RGBA32F:
      *type = V3D_INTERNAL_TYPE_32F; *bpp = V3D_INTERNAL_BPP_128; *bytes = 16; return;
   case MF_FORMAT_RG32F:
      *type = V3D_INTERNAL_TYPE_32F; *bpp = V3D_INTERNAL_BPP_64; *bytes = 8; return;
   case MF_FORMAT_R32F:
      *type = V3D_INTERNAL_TYPE_32F; *bpp = V3D_INTERNAL_BPP_32; *bytes = 4; return;
   default:
      *type = V3D_INTERNAL_TYPE_8; *bpp = V3D_INTERNAL_BPP_32; *bytes = 4; return;
   }
}

bool
reference_format_blends(enum mf_format f)
{
   return !int_target(f) && f != MF_FORMAT_RGBA32F && f != MF_FORMAT_RG32F && f != MF_FORMAT_R32F;
}

/* the tile buffer resolves (DECIMATE_MODE_4X, the average of the samples) 8-bit and 16-bit float
 * formats only (v3dvx_formats.c format_supports_tlb_resolve: internal types 8 and 16F) */
bool
reference_format_tlb_resolvable(enum mf_format f)
{
   uint32_t type, bpp, bytes;
   rt_internal(f, &type, &bpp, &bytes);
   return type == V3D_INTERNAL_TYPE_8 || type == V3D_INTERNAL_TYPE_16F;
}

/* The TMU addresses texels. The TFU and the tiled image layout address
 * whole blocks, including the last partial block of each mip. */
struct mf_block
reference_format_block(enum mf_format fmt)
{
   static const struct mf_block astc[14] = {
      { 4, 4 },  { 5, 4 },  { 5, 5 },  { 6, 5 },   { 6, 6 },   { 8, 5 },   { 8, 6 },
      { 8, 8 },  { 10, 5 }, { 10, 6 }, { 10, 8 },  { 10, 10 }, { 12, 10 }, { 12, 12 },
   };
   if (is_bc(fmt) || is_etc(fmt))
      return astc[0];
   return is_astc(fmt) ? astc[(fmt - MF_FORMAT_ASTC_4X4) % 14] : (struct mf_block){ 1, 1 };
}

static void
uif_layout(uint32_t width, uint32_t height, enum mf_format fmt, uint32_t *stride, uint32_t *padded_h,
               uint32_t *ub_pad, bool *xor_mode)
{
   const uint32_t cpp = format_cpp(fmt);
   const struct mf_block block = reference_format_block(fmt);
   width = DIV_ROUND_UP_U(width, block.width);
   height = DIV_ROUND_UP_U(height, block.height);
   const uint32_t uif_block_w = v3d_utile_width(cpp) * 2;
   const uint32_t uif_block_h = v3d_utile_height(cpp) * 2;
   uint32_t w = ALIGN_U(width, 4 * uif_block_w);
   uint32_t h = ALIGN_U(height, uif_block_h);
   uint32_t pad = uif_ub_pad(h, uif_block_h);
   h += pad * uif_block_h;
   *stride = w * cpp;
   *padded_h = h;
   *ub_pad = pad;
   *xor_mode = ((h / uif_block_h) % (V3D_PAGE_CACHE_SIZE / V3D_UIFBLOCK_ROW_SIZE)) == 0;
}

uint32_t
reference_surface_uif_size_fmt(uint32_t width, uint32_t height, enum mf_format fmt)
{
   uint32_t stride, ph, pad;
   bool x;
   uif_layout(width, height, fmt, &stride, &ph, &pad, &x);
   return stride * ph;
}

uint32_t
reference_surface_uif_size(uint32_t width, uint32_t height)
{
   return reference_surface_uif_size_fmt(width, height, MF_FORMAT_RGBA8_UNORM);
}

void
reference_surface_init_uif(struct mf_surface *s, struct mf_bo *bo, uint32_t offset,
                    uint32_t width, uint32_t height, enum mf_format fmt)
{
   uint32_t stride, ph, pad;
   bool x;
   const uint32_t cpp = format_cpp(fmt);
   uif_layout(width, height, fmt, &stride, &ph, &pad, &x);
   memset(s, 0, sizeof(*s));
   s->bo = bo;
   s->offset = offset;
   s->width = width;
   s->height = height;
   s->stride = stride;
   s->padded_height_ub = ph / (v3d_utile_height(cpp) * 2);
   s->tiling = x ? MF_TILING_UIF_XOR : MF_TILING_UIF_NO_XOR;
   s->format = fmt;
}

void
reference_surface_init_raster(struct mf_surface *s, struct mf_bo *bo, uint32_t offset,
                       uint32_t width, uint32_t height, uint32_t stride, enum mf_format fmt)
{
   memset(s, 0, sizeof(*s));
   s->bo = bo;
   s->offset = offset;
   s->width = width;
   s->height = height;
   s->stride = stride;
   s->tiling = MF_TILING_RASTER;
   s->format = fmt;
}

static enum v3d_tiling_mode
mesa_tiling(enum mf_tiling t)
{
   switch (t) {
   case MF_TILING_UIF_NO_XOR: return V3D_TILING_UIF_NO_XOR;
   case MF_TILING_UIF_XOR:    return V3D_TILING_UIF_XOR;
   case MF_TILING_LINEARTILE: return V3D_TILING_LINEARTILE;
   case MF_TILING_UBLINEAR_1: return V3D_TILING_UBLINEAR_1_COLUMN;
   case MF_TILING_UBLINEAR_2: return V3D_TILING_UBLINEAR_2_COLUMN;
   default:                   return V3D_TILING_RASTER;
   }
}

static uint32_t
minify(uint32_t v, uint32_t level)
{
   v >>= level;
   return v ? v : 1;
}

static uint32_t
next_pot(uint32_t v)
{
   uint32_t p = 1;
   while (p < v)
      p <<= 1;
   return p;
}

/* v3dv_image.c: v3d_setup_plane_slices() for a 2D, single-sample, single-layer tiled
 * image, then the 4096-byte alignment of level 0. */
bool
reference_miptree_layout(struct mf_miptree *mt, uint32_t width, uint32_t height, enum mf_format fmt, uint32_t levels)
{
   memset(mt, 0, sizeof(*mt));
   if (!width || !height || !levels || levels > MF_MAX_LEVELS)
      return false;
   const uint32_t cpp = format_cpp(fmt);
   const uint32_t utile_w = v3d_utile_width(cpp), utile_h = v3d_utile_height(cpp);
   const uint32_t uif_block_w = utile_w * 2, uif_block_h = utile_h * 2;
   /* Round level 1 up to a power of two in blocks, then minify in texels. */
   const struct mf_block block = reference_format_block(fmt);
   const uint32_t pot_width = 2 * block.width * next_pot(DIV_ROUND_UP_U(minify(width, 1), block.width));
   const uint32_t pot_height = 2 * block.height * next_pot(DIV_ROUND_UP_U(minify(height, 1), block.height));
   uint32_t offset = 0;
   mt->levels = levels;
   for (int i = (int)levels - 1; i >= 0; i--) {
      uint32_t lw, lh;
      mt->slice[i].width = minify(width, (uint32_t)i);
      mt->slice[i].height = minify(height, (uint32_t)i);
      if (i < 2) {
         lw = mt->slice[i].width;
         lh = mt->slice[i].height;
      } else {
         lw = minify(pot_width, (uint32_t)i);
         lh = minify(pot_height, (uint32_t)i);
      }
      lw = DIV_ROUND_UP_U(lw, block.width);
      lh = DIV_ROUND_UP_U(lh, block.height);
      enum mf_tiling t;
      if (lw <= utile_w || lh <= utile_h) {
         t = MF_TILING_LINEARTILE;
         lw = ALIGN_U(lw, utile_w);
         lh = ALIGN_U(lh, utile_h);
      } else if (lw <= uif_block_w) {
         t = MF_TILING_UBLINEAR_1;
         lw = ALIGN_U(lw, uif_block_w);
         lh = ALIGN_U(lh, uif_block_h);
      } else if (lw <= 2 * uif_block_w) {
         t = MF_TILING_UBLINEAR_2;
         lw = ALIGN_U(lw, 2 * uif_block_w);
         lh = ALIGN_U(lh, uif_block_h);
      } else {
         lw = ALIGN_U(lw, 4 * uif_block_w);
         lh = ALIGN_U(lh, uif_block_h);
         lh += uif_ub_pad(lh, uif_block_h) * uif_block_h;
         t = ((lh / uif_block_h) % (V3D_PAGE_CACHE_SIZE / V3D_UIFBLOCK_ROW_SIZE)) == 0 ? MF_TILING_UIF_XOR
                                                                                     : MF_TILING_UIF_NO_XOR;
      }
      mt->slice[i].tiling = t;
      mt->slice[i].offset = offset;
      mt->slice[i].stride = lw * cpp;
      mt->slice[i].padded_height = lh;
      uint32_t size = lh * lw * cpp;
      /* the HW aligns level 1's base to a page if level 1 or below could be UIF XOR */
      if (i == 1 && lw > 4 * uif_block_w && lh > PAGE_CACHE_MINUS_1_5_UB_ROWS * uif_block_h)
         size = ALIGN_U(size, V3D_UIFCFG_PAGE_SIZE);
      offset += size;
   }
   const uint32_t shift = ALIGN_U(mt->slice[0].offset, 4096u) - mt->slice[0].offset;
   for (uint32_t i = 0; i < levels; i++)
      mt->slice[i].offset += shift;
   mt->size = offset + shift;
   return true;
}

void
reference_surface_init_miptree_level(struct mf_surface *s, struct mf_bo *bo, uint32_t base,
                              const struct mf_miptree *mt, uint32_t level, enum mf_format fmt)
{
   const uint32_t cpp = format_cpp(fmt);
   memset(s, 0, sizeof(*s));
   s->bo = bo;
   s->offset = base + mt->slice[level].offset;
   s->width = mt->slice[level].width;
   s->height = mt->slice[level].height;
   s->stride = mt->slice[level].stride;
   s->tiling = mt->slice[level].tiling;
   if (s->tiling == MF_TILING_UIF_NO_XOR || s->tiling == MF_TILING_UIF_XOR)
      s->padded_height_ub = mt->slice[level].padded_height / (v3d_utile_height(cpp) * 2);
   s->format = fmt;
   s->levels = level == 0 ? mt->levels : 1;
}

static uint32_t
surface_ub_pad(const struct mf_surface *s)
{
   uint32_t stride, ph, pad;
   bool x;
   uif_layout(s->width, s->height, s->format, &stride, &ph, &pad, &x);
   return pad;
}

bool
reference_tfu_raster_to_uif(struct mf_device *dev, const struct mf_surface *src,
                     const struct mf_surface *dst, struct mf_submit_tfu *tfu)
{
   (void)dev;
   if (src->tiling != MF_TILING_RASTER || dst->tiling == MF_TILING_RASTER ||
       src->width != dst->width || src->height != dst->height)
      return false;
   /* the TFU copies texels: any format of the same size (v3dv_get_compatible_tfu_format) */
   const uint32_t cpp = format_cpp(src->format);
   uint32_t otype;
   switch (cpp) {
   case 1:  otype = TEXTURE_DATA_FORMAT_R8; break;
   case 2:  otype = TEXTURE_DATA_FORMAT_R16F; break;
   case 4:  otype = TEXTURE_DATA_FORMAT_RGBA8; break;
   case 8:  otype = TEXTURE_DATA_FORMAT_RGBA16F; break;
   case 16: otype = TEXTURE_DATA_FORMAT_RGBA32F; break;
   default: return false;
   }
   if (format_cpp(dst->format) != cpp || src->stride % cpp)
      return false;
   memset(tfu, 0, sizeof(*tfu));
   /* v3dvx_meta_common.c: v3dX(meta_emit_tfu_job), V3D 7.1 branch */
   const struct mf_block block = reference_format_block(dst->format);
   tfu->ios = (DIV_ROUND_UP_U(dst->height, block.height) << 16) | DIV_ROUND_UP_U(dst->width, block.width);
   tfu->bo_handles[0] = dst->bo->handle;
   tfu->bo_handles[1] = src->bo != dst->bo ? src->bo->handle : 0;
   if (dst->bo->no_sync) {
      tfu->bo_pre_nosync_mask |= (1u << 0);
      tfu->bo_post_nosync_mask |= (1u << 0);
   } else if (dst->bo->no_post_sync) {
      tfu->bo_post_nosync_mask |= (1u << 0);
   }
   if (src->bo != dst->bo) {
      if (src->bo->no_sync)
         tfu->bo_pre_nosync_mask |= (1u << 1);
      /* TFU only reads src->bo: never needs post-sync. */
      tfu->bo_post_nosync_mask |= (1u << 1);
   }
   {
      uint64_t sb = 0, skb = 0;
      const uint64_t dsz = (dst->bo->size && dst->bo->size != ~0u) ? (uint64_t)dst->bo->size : 0;
      const uint64_t ssz = (src->bo->size && src->bo->size != ~0u) ? (uint64_t)src->bo->size : 0;
      if (dst->bo->map || dst->bo->client_mapped) {
         if (tfu->bo_pre_nosync_mask & (1u << 0)) skb += dsz; else sb += dsz;
         if (tfu->bo_post_nosync_mask & (1u << 0)) skb += dsz; else sb += dsz;
      }
      if (src->bo != dst->bo && (src->bo->map || src->bo->client_mapped)) {
         if (tfu->bo_pre_nosync_mask & (1u << 1)) skb += ssz; else sb += ssz;
         skb += ssz;
      }
      if (sb || skb)
         mf_perf_record_sync(0, sb, skb, 0, 0);
   }
   tfu->iia = src->bo->offset + src->offset;
   tfu->icfg = (V3D71_TFU_ICFG_FORMAT_RASTER << V3D71_TFU_ICFG_IFORMAT_SHIFT) |
               (otype << V3D71_TFU_ICFG_OTYPE_SHIFT);
   tfu->ioa = dst->bo->offset + dst->offset;
   tfu->v71_ioc = (uint32_t)(V3D71_TFU_IOC_FORMAT_LINEARTILE +
                             (mesa_tiling(dst->tiling) - V3D_TILING_LINEARTILE))
                  << V3D71_TFU_IOC_FORMAT_SHIFT;
   /* padded height in UIF blocks */
   tfu->v71_ioc |= dst->padded_height_ub << V3D71_TFU_IOC_STRIDE_SHIFT;
   tfu->iis = src->stride / cpp;
   return true;
}

void
reference_job_add_bo(struct mf_job *job, struct mf_bo *bo)
{
   for (uint32_t i = 0; i < job->bo_count; i++)
      if (job->bos[i] == bo || (bo->handle && job->bos[i]->handle == bo->handle))
         return;
   if (job->bo_count >= MF_MAX_JOB_BOS) {
      job->failed = true;
      return;
   }
   job->bos[job->bo_count++] = bo;
}

void
reference_job_set_zs_targets(struct mf_job *job, const struct mf_zs_target targets[2],
                      enum mf_format depth_format, float clear_depth, uint8_t clear_stencil)
{
   job->has_zs = true;
   job->zs_format = depth_format;
   job->clear_depth = clear_depth;
   job->clear_stencil = clear_stencil;
   for (unsigned i = 0; i < 2; ++i) {
      job->zs[i] = targets[i];
      if (targets[i].surf.bo)
         reference_job_add_bo(job, targets[i].surf.bo);
   }
}

void
reference_job_set_zs(struct mf_job *job, const struct mf_surface *zs, enum mf_format zs_format,
              enum mf_load_action zs_load, bool zs_store,
              float clear_depth, uint8_t clear_stencil)
{
   struct mf_zs_target targets[2] = {0};
   if (zs) {
      targets[0].surf = *zs;
      targets[0].load = zs_load == MF_LOAD_LOAD;
      targets[0].store = zs_store;
   }
   reference_job_set_zs_targets(job, targets, zs ? zs->format : zs_format, clear_depth, clear_stencil);
}

void
reference_job_pool_finish(struct mf_device *dev, struct mf_job_pool *pool)
{
   mf_bo_destroy(dev, pool->bcl);
   mf_bo_destroy(dev, pool->rcl);
   mf_bo_destroy(dev, pool->indirect);
   mf_bo_destroy(dev, pool->tile_alloc);
   mf_bo_destroy(dev, pool->tile_state);
   memset(pool, 0, sizeof(*pool));
}

bool
reference_job_has_room(const struct mf_job *job, uint32_t bcl_bytes, uint32_t indirect_bytes)
{
   return !job->failed && mf_cl_offset(&job->bcl) + bcl_bytes < job->bcl.size &&
          mf_cl_offset(&job->indirect) + indirect_bytes < job->indirect.size;
}

/* the frame in supertiles: at most 255 of them, each st_w x st_h tiles */
static void
supertile_grid(const struct mf_job *job, uint32_t *st_w, uint32_t *st_h, uint32_t *fw, uint32_t *fh)
{
   const PectinGrid grid = pectin_grid(job->draw_tiles_x, job->draw_tiles_y, 255);
   *st_w = grid.width;
   *st_h = grid.height;
   *fw = grid.columns;
   *fh = grid.rows;
}

static bool
cover_usable(const struct mf_job *job)
{
   return job->tile_cover && job->render_bbox_only && !job->general && !job->has_zs && job->has_color &&
          job->load == MF_LOAD_LOAD && (job->draw_count > 0 || job->copy_only) &&
          job->cover_draws == job->draw_count;
}

static bool
rect_clip(const struct mf_job *job, const struct mf_rect *r, struct mf_rect *o)
{
   o->x0 = r->x0 > 0 ? r->x0 : 0;
   o->y0 = r->y0 > 0 ? r->y0 : 0;
   o->x1 = r->x1 < (int)job->width ? r->x1 : (int)job->width;
   o->y1 = r->y1 < (int)job->height ? r->y1 : (int)job->height;
   return o->x0 < o->x1 && o->y0 < o->y1;
}

bool
reference_job_touches(const struct mf_job *job, const struct mf_rect *rect)
{
   struct mf_rect r;
   if (!cover_usable(job))
      return true;
   if (!rect_clip(job, rect, &r))
      return false;
   uint32_t st_w, st_h, fw, fh;
   supertile_grid(job, &st_w, &st_h, &fw, &fh);
   const int sw = (int)(st_w * job->tile_w), sh = (int)(st_h * job->tile_h);
   for (int y = r.y0 / sh; y <= (r.y1 - 1) / sh; y++)
      for (int x = r.x0 / sw; x <= (r.x1 - 1) / sw; x++) {
         const uint32_t b = (uint32_t)y * fw + (uint32_t)x;
         if (job->cover_touch[b / 32] & (1u << (b % 32)))
            return true;
      }
   return false;
}

static void
touch_supertiles(struct mf_job *job, const struct mf_rect *touch, uint32_t ntouch)
{
   uint32_t st_w, st_h, fw, fh;
   supertile_grid(job, &st_w, &st_h, &fw, &fh);
   const int sw = (int)(st_w * job->tile_w), sh = (int)(st_h * job->tile_h);
   struct mf_rect r;
   for (uint32_t i = 0; i < ntouch; i++) {
      if (!rect_clip(job, &touch[i], &r))
         continue;
      for (int y = r.y0 / sh; y <= (r.y1 - 1) / sh; y++)
         for (int x = r.x0 / sw; x <= (r.x1 - 1) / sw; x++) {
            const uint32_t b = (uint32_t)y * fw + (uint32_t)x;
            job->cover_touch[b / 32] |= 1u << (b % 32);
         }
   }
}

static bool
job_copy(struct mf_job *job, const struct mf_surface *copy, const struct mf_rect *rects, uint32_t n)
{
   if (job->failed || job->general || job->has_zs || job->has_color1 || job->has_copy || !job->has_color ||
       job->bo_count >= MF_MAX_JOB_BOS || copy->format != job->color.format ||
       copy->width != job->width || copy->height != job->height || copy->bo->handle == job->color.bo->handle)
      return false;
   reference_job_add_bo(job, copy->bo);
   job->copy = *copy;
   job->has_copy = true;
   /* The bounding box selects the tiles when some draw did not report its rectangles. */
   for (uint32_t i = 0; i < n; i++) {
      struct mf_rect r;
      if (!rect_clip(job, &rects[i], &r))
         continue;
      const bool empty = job->bb_x1 <= job->bb_x0 || job->bb_y1 <= job->bb_y0;
      if (empty || (uint32_t)r.x0 < job->bb_x0) job->bb_x0 = (uint32_t)r.x0;
      if (empty || (uint32_t)r.y0 < job->bb_y0) job->bb_y0 = (uint32_t)r.y0;
      if (empty || (uint32_t)r.x1 > job->bb_x1) job->bb_x1 = (uint32_t)r.x1;
      if (empty || (uint32_t)r.y1 > job->bb_y1) job->bb_y1 = (uint32_t)r.y1;
   }
   if (job->tile_cover)
      touch_supertiles(job, rects, n);
   return true;
}

bool
reference_job_copy(struct mf_job *job, const struct mf_surface *copy, const struct mf_rect *rects, uint32_t n)
{
   return job->draw_count && job_copy(job, copy, rects, n);
}

bool
reference_job_copy_only(struct mf_job *job, const struct mf_surface *copy, const struct mf_rect *rects, uint32_t n)
{
   if (job->draw_count || job->load != MF_LOAD_LOAD || !job_copy(job, copy, rects, n))
      return false;
   job->copy_only = true;
   return true;
}

void
reference_job_cover(struct mf_job *job, const struct mf_rect *touch, uint32_t ntouch,
             const struct mf_rect *full, uint32_t nfull)
{
   if (!job->tile_cover)
      return;
   uint32_t st_w, st_h, fw, fh;
   supertile_grid(job, &st_w, &st_h, &fw, &fh);
   const int sw = (int)(st_w * job->tile_w), sh = (int)(st_h * job->tile_h);
   job->cover_draws++;
   struct mf_rect r;
   touch_supertiles(job, touch, ntouch);
   if (!nfull)
      return;
   /* Rectangles of one region do not overlap, so their areas within a supertile add up. Without
    * that property only a single rectangle can prove a supertile covered. */
   bool disjoint = nfull <= 64;
   for (uint32_t i = 0; i < nfull && disjoint; i++)
      for (uint32_t k = i + 1; k < nfull; k++)
         if (full[i].x0 < full[k].x1 && full[k].x0 < full[i].x1 &&
             full[i].y0 < full[k].y1 && full[k].y0 < full[i].y1) {
            disjoint = false;
            break;
         }
   uint32_t area[256];
   memset(area, 0, sizeof(area));
   for (uint32_t i = 0; i < nfull; i++) {
      if (!rect_clip(job, &full[i], &r))
         continue;
      for (int y = r.y0 / sh; y <= (r.y1 - 1) / sh; y++)
         for (int x = r.x0 / sw; x <= (r.x1 - 1) / sw; x++) {
            const uint32_t b = (uint32_t)y * fw + (uint32_t)x;
            const int ex = (x + 1) * sw < (int)job->width ? (x + 1) * sw : (int)job->width;
            const int ey = (y + 1) * sh < (int)job->height ? (y + 1) * sh : (int)job->height;
            const int ax = (r.x1 < ex ? r.x1 : ex) - (r.x0 > x * sw ? r.x0 : x * sw);
            const int ay = (r.y1 < ey ? r.y1 : ey) - (r.y0 > y * sh ? r.y0 : y * sh);
            area[b] = disjoint ? area[b] + (uint32_t)(ax * ay) : (uint32_t)(ax * ay);
            if (area[b] == (uint32_t)((ex - x * sw) * (ey - y * sh)))
               job->cover_full[b / 32] |= 1u << (b % 32);
         }
   }
}

uint64_t
reference_job_render_px(const struct mf_job *job)
{
   if (!job->render_bbox_only || job->load != MF_LOAD_LOAD)
      return (uint64_t)job->width * job->height;
   if (job->bb_x1 <= job->bb_x0 || job->bb_y1 <= job->bb_y0)
      return 0;
   if (!cover_usable(job))
      return (uint64_t)(job->bb_x1 - job->bb_x0) * (job->bb_y1 - job->bb_y0);
   uint32_t st_w, st_h, fw, fh;
   supertile_grid(job, &st_w, &st_h, &fw, &fh);
   const uint32_t sw = st_w * job->tile_w, sh = st_h * job->tile_h;
   uint64_t px = 0;
   for (uint32_t b = 0; b < fw * fh; b++)
      if (job->cover_touch[b / 32] & (1u << (b % 32))) {
         const uint32_t x = b % fw * sw, y = b / fw * sh;
         px += (uint64_t)(x + sw < job->width ? sw : job->width - x) * (y + sh < job->height ? sh : job->height - y);
      }
   return px;
}

void
reference_job_destroy(struct mf_job *job)
{
   struct mf_device *dev = job->dev;
   if (job->pooled) {
      job->bcl_bo = job->rcl_bo = job->indirect_bo = job->tile_alloc = job->tile_state = NULL;
      return;
   }
   mf_bo_destroy(dev, job->bcl_bo);
   mf_bo_destroy(dev, job->rcl_bo);
   mf_bo_destroy(dev, job->indirect_bo);
   mf_bo_destroy(dev, job->tile_alloc);
   mf_bo_destroy(dev, job->tile_state);
   job->bcl_bo = job->rcl_bo = job->indirect_bo = job->tile_alloc = job->tile_state = NULL;
}

/* Coverage update from mf_job_call after native branch packet emission. */
static void
reference_merge_coverage(struct mf_job *job, struct mf_job *part)
{
   uint32_t st_w, st_h, fw, fh;
   supertile_grid(job, &st_w, &st_h, &fw, &fh);
   const uint32_t sw = st_w * job->tile_w, sh = st_h * job->tile_h;
   struct mf_rect s = { (int)(part->bb_x0 / sw), (int)(part->bb_y0 / sh), (int)((part->bb_x1 - 1) / sw + 1),
                        (int)((part->bb_y1 - 1) / sh + 1) };
   if (part->tile_cover && part->cover_draws == part->draw_count) {
      struct mf_rect t = { (int)fw, (int)fh, 0, 0 };
      for (uint32_t i = 0; i < 8; i++)
         job->cover_touch[i] |= part->cover_touch[i];
      for (int y = s.y0; y < s.y1; y++)
         for (int x = s.x0; x < s.x1; x++) {
            const uint32_t bit = (uint32_t)y * fw + (uint32_t)x;
            if (!(part->cover_touch[bit / 32] & (1u << (bit % 32))))
               continue;
            t = (struct mf_rect){ x < t.x0 ? x : t.x0, y < t.y0 ? y : t.y0,
                                  x + 1 > t.x1 ? x + 1 : t.x1, y + 1 > t.y1 ? y + 1 : t.y1 };
         }
      if (t.x0 < t.x1)
         s = t;
      job->cover_draws += part->cover_draws;
   } else {
      const struct mf_rect box = { (int)part->bb_x0, (int)part->bb_y0, (int)part->bb_x1, (int)part->bb_y1 };
      touch_supertiles(job, &box, 1);
      job->cover_draws += part->draw_count;
   }
   s = (struct mf_rect){ s.x0 * (int)sw, s.y0 * (int)sh, s.x1 * (int)sw, s.y1 * (int)sh };
   rect_clip(job, &s, &part->store_bounds);

   const bool empty = job->bb_x1 <= job->bb_x0 || job->bb_y1 <= job->bb_y0;
   if (empty || part->bb_x0 < job->bb_x0) job->bb_x0 = part->bb_x0;
   if (empty || part->bb_y0 < job->bb_y0) job->bb_y0 = part->bb_y0;
   if (empty || part->bb_x1 > job->bb_x1) job->bb_x1 = part->bb_x1;
   if (empty || part->bb_y1 > job->bb_y1) job->bb_y1 = part->bb_y1;
   job->draw_count += part->draw_count;
}

/* Submission descriptor from mf_job_end after native RCL emission. */
static bool
reference_finish_submission(struct mf_job *job, struct mf_submit_cl *submit, uint32_t bcl_start, uint32_t bcl_end)
{
   struct mf_cl *rcl = &job->rcl;
   submit->bcl_start = bcl_start;
   submit->bcl_end = bcl_end;
   submit->rcl_start = job->rcl_bo->offset;
   submit->rcl_end = job->rcl_bo->offset + mf_cl_offset(rcl);
   submit->qma = job->tile_alloc->offset;
   submit->qms = job->tile_alloc->size;
   submit->qts = job->tile_state->offset;
   mf_bo_wrote(job->bcl_bo, mf_cl_offset(&job->bcl));
   mf_bo_wrote(job->rcl_bo, mf_cl_offset(rcl));
   mf_bo_wrote(job->indirect_bo, mf_cl_offset(&job->indirect));
   uint64_t cl_sync_bytes = 0, cl_skip_bytes = 0;
   for (uint32_t i = 0; i < job->bo_count; i++) {
      struct mf_bo *b = job->bos[i];
      submit->bo_handles[i] = b->handle;
      submit->bo_upload_bytes[i] = b->upload_bytes;
      const uint64_t bsz = b->upload_bytes ? b->upload_bytes : (b->size && b->size != ~0u) ? (uint64_t)b->size : 0;
      const bool mapped = b->map != NULL || b->client_mapped;
      if (b->no_sync && i < 64) {
         submit->bo_nosync_mask |= 1ull << i;
         if (mapped)
            cl_skip_bytes += bsz;
         /* Only large CPU-mapped buffers benefit from userspace sync. The kernel skips unmapped buffers. */
         if (mapped && b->size >= 65536u && b->size != ~0u)
            submit->prefer_userspace_sync = true;
      } else if (mapped) {
         cl_sync_bytes += bsz;
      }
   }
   if (cl_sync_bytes || cl_skip_bytes)
      mf_perf_record_sync(0, cl_sync_bytes, cl_skip_bytes, 0, 0);
   job->perf_sync_bytes = cl_sync_bytes;
   job->perf_skip_bytes = cl_skip_bytes;
   submit->bo_handle_count = job->bo_count;
   return true;
}

static uint8_t g_scratch[4096];

uint8_t *
reference_cl_reserve(struct mf_cl *cl, uint32_t bytes)
{
   if (mf_cl_offset(cl) + bytes > cl->size || bytes > sizeof(g_scratch)) {
      if (cl->job)
         cl->job->failed = true;
      return g_scratch;
   }
   uint8_t *p = cl->next;
   cl->next += bytes;
   return p;
}

static void
cl_init(struct mf_cl *cl, struct mf_job *job, struct mf_bo *bo, uint32_t readahead)
{
   cl->job = job;
   cl->bo = bo;
   cl->base = cl->next = bo->map;
   /* The CLE prefetches 'cle_readahead' bytes past what it executes; keep
    * them inside the BO (Mesa: v3d_device_info.cle_readahead). */
   cl->size = bo->size > readahead ? bo->size - readahead : 0;
   reference_job_add_bo(job, bo);
}

bool reference_job_begin_targets_layers(struct mf_device *dev, struct mf_job *job,
                                       struct mf_job_pool *pool, const struct mf_rt_target *rts,
                                       uint32_t nrt, uint32_t width, uint32_t height,
                                       uint32_t samples, uint32_t layers);

static bool job_begin_cfg(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *job_pool_arg,
                          const struct mf_surface *color, const struct mf_surface *color1,
                          const struct mf_surface *zs_only, enum mf_load_action load,
                          const float clear_color[4], const uint32_t *tile_cfg, uint32_t layers);

static bool
job_begin(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *job_pool_arg,
          const struct mf_surface *color, const struct mf_surface *color1,
          const struct mf_surface *zs_only, enum mf_load_action load,
          const float clear_color[4])
{
   return job_begin_cfg(dev, job, job_pool_arg, color, color1, zs_only, load, clear_color, NULL, 1);
}

bool
reference_job_begin(struct mf_device *dev, struct mf_job *job, const struct mf_surface *color,
             enum mf_load_action load, const float clear_color[4])
{
   return job_begin(dev, job, NULL, color, NULL, NULL, load, clear_color);
}

bool
reference_job_begin_pooled(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *pool,
                    const struct mf_surface *color, enum mf_load_action load,
                    const float clear_color[4])
{
   return job_begin(dev, job, pool, color, NULL, NULL, load, clear_color);
}

bool
reference_job_begin_pooled_mrt(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *pool,
                        const struct mf_surface *color0, const struct mf_surface *color1,
                        enum mf_load_action load, const float clear_color[4])
{
   return job_begin(dev, job, pool, color0, color1, NULL, load, clear_color);
}

bool
reference_job_begin_depth_only(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *pool,
                        const struct mf_surface *zs, enum mf_load_action zs_load,
                        bool zs_store, float clear_depth, uint8_t clear_stencil)
{
   if (!zs)
      return false;
   if (!job_begin(dev, job, pool, NULL, NULL, zs, MF_LOAD_DONT_CARE, NULL))
      return false;
   reference_job_set_zs(job, zs, zs->format, zs_load, zs_store, clear_depth, clear_stencil);
   return !job->failed;
}

bool
reference_job_begin_targets(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *pool,
                     const struct mf_rt_target *rts, uint32_t nrt, uint32_t width, uint32_t height,
                     uint32_t samples)
{
   return reference_job_begin_targets_layers(dev, job, pool, rts, nrt, width, height, samples, 1);
}

bool
reference_job_begin_targets_layers(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *pool,
                            const struct mf_rt_target *rts, uint32_t nrt, uint32_t width, uint32_t height,
                            uint32_t samples, uint32_t layers)
{
   if (nrt > MF_MAX_RTS || !width || !height || (samples != 1 && samples != 4))
      return false;
   if (!layers)
      layers = 1;
   if (layers > MF_MAX_LAYERS || (layers > 1 && samples != 1))
      return false;
   const bool msaa = samples == 4;
   /* a dimensions-only surface for the common set-up; targets come after */
   struct mf_surface dim;
   memset(&dim, 0, sizeof(dim));
   dim.width = width;
   dim.height = height;
   dim.format = MF_FORMAT_RGBA8_UNORM;
   uint32_t max_bpp = V3D_INTERNAL_BPP_32, total = 0, used = 0;
   for (uint32_t i = 0; i < nrt; i++) {
      if (!rts[i].surf.bo)
         continue;
      uint32_t type, bpp, bytes;
      rt_internal(rts[i].surf.format, &type, &bpp, &bytes);
      if (bpp > max_bpp)
         max_bpp = bpp;
      total += bytes;
      used = i + 1;
   }
   /* 4x: the tile buffer holds four samples per pixel - smaller tiles (v3d_choose_tile_size) */
   const uint32_t tile_cfg[4] = { used ? used : 1, max_bpp, total ? total : 4, msaa };
   if (!job_begin_cfg(dev, job, pool, NULL, NULL, &dim, MF_LOAD_DONT_CARE, NULL, tile_cfg, layers))
      return false;
   job->general = true;
   job->msaa = msaa;
   job->nrt = used;
   for (uint32_t i = 0; i < used; i++) {
      job->rt[i] = rts[i];
      if (rts[i].surf.bo)
         reference_job_add_bo(job, rts[i].surf.bo);
      if (!msaa || !rts[i].surf.bo)
         memset(&job->rt[i].resolve, 0, sizeof(job->rt[i].resolve));
      else if (rts[i].resolve.bo && !reference_format_tlb_resolvable(rts[i].surf.format))
         job->failed = true;
      else if (rts[i].resolve.bo)
         reference_job_add_bo(job, rts[i].resolve.bo);
   }
   return !job->failed;
}

/* tile_cfg (general passes): { render targets, max internal bpp, total bytes per pixel, 4x MSAA } */
static bool
job_begin_cfg(struct mf_device *dev, struct mf_job *job, struct mf_job_pool *job_pool_arg,
              const struct mf_surface *color, const struct mf_surface *color1,
              const struct mf_surface *zs_only, enum mf_load_action load,
              const float clear_color[4], const uint32_t *tile_cfg, uint32_t layers)
{
   memset(job, 0, sizeof(*job));
   job->dev = dev;
   job->layers = layers ? layers : 1;
   if (color) {
      job->color = *color;
      job->has_color = true;
   }
   if (color1) {
      job->color1 = *color1;
      job->has_color1 = true;
   }
   const struct mf_surface *dim_s = color ? color : zs_only;
   if (!dim_s)
      return false;
   job->load = load;
   job->clear_depth = 1.0f;
   if (clear_color)
      memcpy(job->clear_color, clear_color, sizeof(job->clear_color));
   job->width = dim_s->width;
   job->height = dim_s->height;

   /* 32bpp or 64bpp (RGBA16F, BGR10A2) color, 1 or 2 RTs, no MSAA, no double buffer */
   const bool is_f16 = color && (color->format == MF_FORMAT_RGBA16F || color->format == MF_FORMAT_BGR10A2_UNORM);
   const uint32_t nrt = color1 ? 2u : 1u;
   const uint32_t max_bpp = is_f16 ? V3D_INTERNAL_BPP_64 : V3D_INTERNAL_BPP_32;
   const uint32_t total_bpp = (is_f16 ? 8u : 4u) + (color1 ? 4u : 0u);
   if (tile_cfg)
      v3d_choose_tile_size(dev->devinfo, tile_cfg[0], tile_cfg[1], tile_cfg[2], tile_cfg[3] != 0, false,
                           &job->tile_w, &job->tile_h);
   else
      v3d_choose_tile_size(dev->devinfo, nrt, max_bpp, total_bpp, false, false, &job->tile_w, &job->tile_h);
   job->draw_tiles_x = DIV_ROUND_UP_U(job->width, job->tile_w);
   job->draw_tiles_y = DIV_ROUND_UP_U(job->height, job->tile_h);

   const uint32_t ra = dev->devinfo->cle_readahead;
   /* tile lists and tile state for every layer (v3dv_cmd_buffer.c job_allocate_tile_state) */
   const uint32_t tiles = job->draw_tiles_x * job->draw_tiles_y * job->layers;
   /* each further layer: its tile list base, generic tile list pointer and up to 256 supertiles */
   const uint32_t rcl_size = 64 * 1024 + (job->layers - 1) * 1024;
   struct mf_job_pool *pool = job_pool_arg;
   if (pool) {
      job->pooled = true;
      if (pool->rcl && pool->rcl->size < rcl_size + ra) {
         mf_bo_destroy(dev, pool->rcl);
         pool->rcl = mf_bo_create(dev, rcl_size + ra, "RCL");
      }
      if (!pool->bcl) {
         pool->bcl = mf_bo_create(dev, (pool->bcl_size ? pool->bcl_size : 64 * 1024) + ra, "BCL");
         pool->rcl = mf_bo_create(dev, rcl_size + ra, "RCL");
         pool->indirect = mf_bo_create(dev, (pool->indirect_size ? pool->indirect_size : 256 * 1024) + ra,
                                       "indirect");
      }
      if (pool->tiles < tiles || !pool->tile_alloc || !pool->tile_state) {
         mf_bo_destroy(dev, pool->tile_alloc);
         mf_bo_destroy(dev, pool->tile_state);
         uint32_t ta = ALIGN_U(tiles * 64, 4096) + 8192 + 512 * 1024;
         pool->tile_alloc = mf_bo_create_ex(dev, ta, "tile_alloc", false);
         pool->tile_state = mf_bo_create_ex(dev, tiles * 256, "TSDA", false);
         pool->tiles = tiles;
      }
      job->bcl_bo = pool->bcl;
      job->rcl_bo = pool->rcl;
      job->indirect_bo = pool->indirect;
      job->tile_alloc = pool->tile_alloc;
      job->tile_state = pool->tile_state;
   } else {
      job->bcl_bo = mf_bo_create(dev, 64 * 1024 + ra, "BCL");
      job->rcl_bo = mf_bo_create(dev, rcl_size + ra, "RCL");
      job->indirect_bo = mf_bo_create(dev, 256 * 1024 + ra, "indirect");
      /* v3d_job.c: alloc_tile_state() */
      uint32_t tile_alloc_size = tiles * 64;
      tile_alloc_size = ALIGN_U(tile_alloc_size, 4096) + 8192 + 512 * 1024;
      job->tile_alloc = mf_bo_create_ex(dev, tile_alloc_size, "tile_alloc", false);
      job->tile_state = mf_bo_create_ex(dev, tiles * 256, "TSDA", false);
   }
   if (!job->bcl_bo || !job->rcl_bo || !job->indirect_bo || !job->tile_alloc || !job->tile_state)
      return false;

   cl_init(&job->bcl, job, job->bcl_bo, ra);
   cl_init(&job->rcl, job, job->rcl_bo, ra);
   cl_init(&job->indirect, job, job->indirect_bo, ra);
   reference_job_add_bo(job, job->tile_alloc);
   reference_job_add_bo(job, job->tile_state);
   if (color)
      reference_job_add_bo(job, color->bo);
   if (color1)
      reference_job_add_bo(job, color1->bo);

   /* v3dvx_cmd_buffer.c: job_emit_binning_prolog() */
   mf_cl_emit(&job->bcl, NUMBER_OF_LAYERS, cfg) {
      cfg.number_of_layers = job->layers;
   }
   mf_cl_emit(&job->bcl, TILE_BINNING_MODE_CFG, cfg) {
      cfg.width_in_pixels = job->width;
      cfg.height_in_pixels = job->height;
      cfg.log2_tile_width = log2_tile_size(job->tile_w);
      cfg.log2_tile_height = log2_tile_size(job->tile_h);
   }
   /* There's definitely nothing in the VCD cache we want. */
   mf_cl_emit(&job->bcl, FLUSH_VCD_CACHE, bin);
   /* Disable any leftover OQ state from another job. */
   mf_cl_emit(&job->bcl, OCCLUSION_QUERY_COUNTER, counter);
   /* "Binning mode lists must have a Start Tile Binning item (6) after any
    *  prefix state data before the binning list proper starts." */
   mf_cl_emit(&job->bcl, START_TILE_BINNING, bin);
   job->draws_at = mf_cl_offset(&job->bcl);
   return !job->failed;
}

static bool
part_memory(const struct mf_job *part, const struct mf_bo *bo)
{
   return bo == part->rcl_bo || bo == part->tile_alloc || bo == part->tile_state;
}

bool
reference_job_call(struct mf_job *job, struct mf_job *part)
{
   const struct mf_rt_target *rt = &part->rt[0];
   const struct mf_surface *a = &job->color, *b = &rt->surf;
   if (job->failed || job->general || !job->has_color || job->has_color1 || job->has_copy || job->has_zs ||
       part->failed || !part->general || part->nrt != 1 || part->layers != 1 || part->msaa || part->has_zs ||
       !part->draw_count || !part->render_bbox_only || rt->load != MF_LOAD_LOAD || !rt->store || rt->resolve.bo ||
       !b->bo || a->bo->handle != b->bo->handle || a->format != b->format ||
       (a->format != MF_FORMAT_RGBA8_UNORM && a->format != MF_FORMAT_BGRA8_UNORM && a->format != MF_FORMAT_RGBA16F) ||
       a->offset != b->offset || a->stride != b->stride || a->tiling != b->tiling ||
       job->width != part->width || job->height != part->height || job->tile_w != part->tile_w ||
       job->tile_h != part->tile_h || part->bb_x1 <= part->bb_x0 || part->bb_y1 <= part->bb_y0 ||
       !reference_job_has_room(job, 1024, 4096) || !reference_job_has_room(part, 64, 0))
      return false;
   uint32_t fresh = 0;
   for (uint32_t i = 0; i < part->bo_count; i++) {
      bool known = part_memory(part, part->bos[i]);
      for (uint32_t k = 0; k < job->bo_count && !known; k++)
         known = job->bos[k] == part->bos[i] || (part->bos[i]->handle && job->bos[k]->handle == part->bos[i]->handle);
      fresh += !known;
   }
   if (job->bo_count + fresh > MF_MAX_JOB_BOS)
      return false;
   for (uint32_t i = 0; i < part->bo_count; i++) {
      struct mf_bo *bo = part->bos[i];
      if (part_memory(part, bo))
         continue;
      for (uint32_t k = 0; k < job->bo_count; k++)
         if (job->bos[k]->handle == bo->handle && !bo->no_sync)
            job->bos[k]->no_sync = false;
      reference_job_add_bo(job, bo);
   }
   mf_cl_emit(&part->bcl, RETURN_FROM_SUB_LIST, ret);
   mf_bo_wrote(part->bcl_bo, mf_cl_offset(&part->bcl));
   mf_bo_wrote(part->indirect_bo, mf_cl_offset(&part->indirect));
   mf_cl_emit(&job->bcl, BRANCH_TO_SUB_LIST, branch) {
      branch.address = mf_addr(part->bcl_bo, part->draws_at);
   }

   reference_merge_coverage(job, part);
   return !job->failed;
}

/* RCL and clear conversions from mfv3d_job.c at ca71b5d. */
/* V3D keeps RGBA in the tile buffer. Both texture sampling and tile
 * transfers exchange red and blue at the memory boundary. */
static bool
swap_rb(enum mf_format f)
{
   return f == MF_FORMAT_BGRA8_UNORM || f == MF_FORMAT_BGRA8_SRGB || f == MF_FORMAT_BGR10A2_UNORM ||
          f == MF_FORMAT_BGR5A1;
}

/* 1 for unorm, -1 for snorm, 0 for integers */
static int
int_target_norm(enum mf_format fmt)
{
   return fmt >= MF_FORMAT_R16_UNORM && fmt <= MF_FORMAT_RGBA16_UNORM ? 1
        : fmt >= MF_FORMAT_R16_SNORM && fmt <= MF_FORMAT_RGBA8_SNORM ? -1 : 0;
}

static uint16_t
f32_to_f16(float f)
{
   uint32_t x;
   memcpy(&x, &f, 4);
   const uint32_t sign = (x >> 16) & 0x8000u;
   int32_t e = (int32_t)((x >> 23) & 0xff) - 127 + 15;
   uint32_t m = x & 0x7fffffu;
   if (((x >> 23) & 0xff) == 0xff)
      return (uint16_t)(sign | 0x7c00u | (m ? 0x200u : 0));
   if (e >= 31)
      return (uint16_t)(sign | 0x7c00u);
   if (e <= 0) {
      if (e < -10)
         return (uint16_t)sign;
      m |= 0x800000u;
      const uint32_t shift = (uint32_t)(14 - e);
      uint32_t h = m >> shift;
      const uint32_t rem = m & ((1u << shift) - 1), half = 1u << (shift - 1);
      if (rem > half || (rem == half && (h & 1)))
         h++;
      return (uint16_t)(sign | h);
   }
   uint32_t h = ((uint32_t)e << 10) | (m >> 13);
   const uint32_t rem = m & 0x1fffu;
   if (rem > 0x1000u || (rem == 0x1000u && (h & 1)))
      h++;
   return (uint16_t)(sign | h);
}

/* Round the scaled value once. A float32 intermediate can turn 0.3f × 255 into a tie. */
static uint32_t
unorm8_clear(double v)
{
   return (uint32_t)floor(v * 255.0 + 0.5);
}

/* Shader outputs are limited to the format's range before blending, as on Apple GPUs. */
static uint32_t
rt_type_clamp(enum mf_format f, uint32_t type)
{
   switch (type) {
   case V3D_INTERNAL_TYPE_8I:   return V3D_RENDER_TARGET_TYPE_CLAMP_8I_CLAMPED;
   case V3D_INTERNAL_TYPE_8UI:  return V3D_RENDER_TARGET_TYPE_CLAMP_8UI_CLAMPED;
   case V3D_INTERNAL_TYPE_16I:   /* the shader writes snorm without sign extension */
      return int_target_norm(f) ? V3D_RENDER_TARGET_TYPE_CLAMP_16I : V3D_RENDER_TARGET_TYPE_CLAMP_16I_CLAMPED;
   case V3D_INTERNAL_TYPE_16UI: return V3D_RENDER_TARGET_TYPE_CLAMP_16UI_CLAMPED;
   case V3D_INTERNAL_TYPE_32I:  return V3D_RENDER_TARGET_TYPE_CLAMP_32I;
   case V3D_INTERNAL_TYPE_32UI: return V3D_RENDER_TARGET_TYPE_CLAMP_32UI;
   case V3D_INTERNAL_TYPE_32F:  return V3D_RENDER_TARGET_TYPE_CLAMP_32F;
   case V3D_INTERNAL_TYPE_16F:
      return f == MF_FORMAT_RG11B10F ? V3D_RENDER_TARGET_TYPE_CLAMP_16F_CLAMP_POS
           : f == MF_FORMAT_RGBA16F || f == MF_FORMAT_RG16F || f == MF_FORMAT_R16F ? V3D_RENDER_TARGET_TYPE_CLAMP_16F
                                                                                 : V3D_RENDER_TARGET_TYPE_CLAMP_16F_CLAMP_NORM;
   default: return V3D_RENDER_TARGET_TYPE_CLAMP_8;
   }
}

/* Clear colour words as the tile buffer holds them (v3dvx_device.c
 * get_hw_clear_color). BGRA targets are swapped by the load/store
 * packets, so the tile buffer is RGBA for them too. */
static void
rt_clear_words(enum mf_format f, const double c[4], uint32_t w[4])
{
   uint32_t type, bpp, bytes;
   rt_internal(f, &type, &bpp, &bytes);
   memset(w, 0, 4 * sizeof(uint32_t));
   if (f == MF_FORMAT_BGR10_XR) {
      /* A clear uses round-half-up and has no alpha. Keep the 30-bit word
       * integral throughout, as a float cannot carry every packed value. */
      for (unsigned i = 0; i < 3; i++) {
         const double code = c[i] * 510.0 + 384.0;
         const uint32_t v = !(code > 0) ? 0 : code >= 1023 ? 1023 : (uint32_t)(code + 0.5);
         w[0] |= v << (20 - i * 10);
      }
      return;
   }
   if (f == MF_FORMAT_RGB9E5) {
      const float rgb[3] = { (float)c[0], (float)c[1], (float)c[2] };
      w[0] = float3_to_rgb9e5(rgb);
      return;
   }
   switch (type) {
   case V3D_INTERNAL_TYPE_16F: {
      const uint32_t clamp = rt_type_clamp(f, type);
      float v[4];
      for (int i = 0; i < 4; i++) {
         v[i] = (float)c[i];
         if (clamp != V3D_RENDER_TARGET_TYPE_CLAMP_16F && !(v[i] > 0.0f))
            v[i] = 0.0f;
         if (clamp == V3D_RENDER_TARGET_TYPE_CLAMP_16F_CLAMP_NORM && v[i] > 1.0f)
            v[i] = 1.0f;
      }
      w[0] = f32_to_f16(v[0]) | (uint32_t)f32_to_f16(v[1]) << 16;
      w[1] = f32_to_f16(v[2]) | (uint32_t)f32_to_f16(v[3]) << 16;
      break;
   }
   case V3D_INTERNAL_TYPE_32F:
      for (uint32_t i = 0; i < bytes / 4; i++) {
         const float v = (float)c[i];
         memcpy(&w[i], &v, 4);
      }
      break;
   case V3D_INTERNAL_TYPE_8I:
   case V3D_INTERNAL_TYPE_8UI:
   case V3D_INTERNAL_TYPE_16I:
   case V3D_INTERNAL_TYPE_16UI:
   case V3D_INTERNAL_TYPE_32I:
   case V3D_INTERNAL_TYPE_32UI: {
      const bool is_signed = type == V3D_INTERNAL_TYPE_8I || type == V3D_INTERNAL_TYPE_16I || type == V3D_INTERNAL_TYPE_32I;
      const unsigned size = type <= V3D_INTERNAL_TYPE_8UI ? 8 : type <= V3D_INTERNAL_TYPE_16UI ? 16 : 32;
      const int norm = int_target_norm(f);
      for (unsigned i = 0; i < bytes * 8 / size; i++) {
         /* RGB10A2_UINT is wider in the tile buffer than in memory */
         const unsigned bits = f != MF_FORMAT_RGB10A2_UINT ? size : i < 3 ? 10 : 2;
         const double max = ldexp(1.0, (int)bits - is_signed) - 1.0, min = norm < 0 ? -max : is_signed ? -max - 1.0 : 0.0;
         const double v = norm ? round(c[i] * max) : c[i];
         const int64_t code = !(v > min) ? (int64_t)min : v >= max ? (int64_t)max : (int64_t)v;
         w[i * size / 32] |= ((uint32_t)code & (size == 32 ? ~0u : (1u << size) - 1)) << (i * size % 32);
      }
      break;
   }
   default:
      for (int i = 0; i < 4; i++) {
         const double v = c[i] < 0.0 ? 0.0 : (c[i] > 1.0 ? 1.0 : c[i]);
         w[0] |= unorm8_clear(v) << (8 * i);
      }
      break;
   }
}

static uint32_t
mem_format(enum mf_tiling t)
{
   switch (t) {
   case MF_TILING_UIF_NO_XOR: return V3D_MEMORY_FORMAT_UIF_NO_XOR;
   case MF_TILING_UIF_XOR:    return V3D_MEMORY_FORMAT_UIF_XOR;
   default:                   return V3D_MEMORY_FORMAT_RASTER;
   }
}

/* ------------------------------------------------------------------------ */
/* Job end: BCL epilogue, generic tile list, RCL                             */
/* ------------------------------------------------------------------------ */

static void
pack_clear_color_rgba8(const float c[4], uint32_t *out)
{
   uint32_t v = 0;
   for (int i = 0; i < 4; i++) {
      float f = c[i] < 0.0f ? 0.0f : (c[i] > 1.0f ? 1.0f : c[i]);
      v |= unorm8_clear(f) << (8 * i);
   }
   *out = v;   /* TLB holds RGBA; BGRA swaps on load/store (r_b_swap) */
}

static uint32_t
rt_img_format(enum mf_format f)
{
   if (int_target(f))
      return int_target(f)->image;
   switch (f) {
   case MF_FORMAT_RG16F:         return V3D_OUTPUT_IMAGE_FORMAT_RG16F;
   case MF_FORMAT_R16F:          return V3D_OUTPUT_IMAGE_FORMAT_R16F;
   case MF_FORMAT_RGBA32F:       return V3D_OUTPUT_IMAGE_FORMAT_RGBA32F;
   case MF_FORMAT_RG32F:         return V3D_OUTPUT_IMAGE_FORMAT_RG32F;
   case MF_FORMAT_R32F:          return V3D_OUTPUT_IMAGE_FORMAT_R32F;
   case MF_FORMAT_R8_UNORM:      return V3D_OUTPUT_IMAGE_FORMAT_R8;
   case MF_FORMAT_RG8_UNORM:     return V3D_OUTPUT_IMAGE_FORMAT_RG8;
   case MF_FORMAT_RGB565:        return V3D_OUTPUT_IMAGE_FORMAT_BGR565;
   case MF_FORMAT_RGBA4:         return V3D_OUTPUT_IMAGE_FORMAT_ABGR4444;
   case MF_FORMAT_RGB5A1:        return V3D_OUTPUT_IMAGE_FORMAT_ABGR1555;
   case MF_FORMAT_BGR5A1:        return V3D_OUTPUT_IMAGE_FORMAT_RGBA5551;
   case MF_FORMAT_BGR10A2_UNORM:
   case MF_FORMAT_RGB10A2_UNORM: return V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2;
   case MF_FORMAT_RG11B10F:      return V3D_OUTPUT_IMAGE_FORMAT_R11F_G11F_B10F;
   case MF_FORMAT_RGBA8_SRGB:
   case MF_FORMAT_BGRA8_SRGB:    return V3D_OUTPUT_IMAGE_FORMAT_SRGB8_ALPHA8;
   case MF_FORMAT_RGBA16F:  return V3D_OUTPUT_IMAGE_FORMAT_RGBA16F;
   case MF_FORMAT_S8:       return V3D_OUTPUT_IMAGE_FORMAT_S8;
   case MF_FORMAT_D32F:     return V3D_OUTPUT_IMAGE_FORMAT_D32F;
   case MF_FORMAT_D24S8:    return V3D_OUTPUT_IMAGE_FORMAT_D24S8;
   case MF_FORMAT_D16:      return V3D_OUTPUT_IMAGE_FORMAT_D16;
   default:                 return V3D_OUTPUT_IMAGE_FORMAT_RGBA8;
   }
}

static enum V3D71_Internal_Depth_Type
internal_depth_type(enum mf_format f)
{
   switch (f) {
   case MF_FORMAT_D24S8: return V3D_INTERNAL_TYPE_DEPTH_24;
   case MF_FORMAT_D16:   return V3D_INTERNAL_TYPE_DEPTH_16;
   default:              return V3D_INTERNAL_TYPE_DEPTH_32F;
   }
}

static uint32_t
zs_buffer_id(enum mf_format f)
{
   return f == MF_FORMAT_S8 ? STENCIL : f == MF_FORMAT_D24S8 ? ZSTENCIL : Z;
}

static void
emit_zs_loads(struct mf_job *job, struct mf_cl *cl, uint32_t layer)
{
   for (unsigned i = 0; i < 2; ++i) {
      const struct mf_zs_target *t = &job->zs[i];
      const struct mf_surface *zs = &t->surf;
      if (!zs->bo || !t->load) continue;
      mf_cl_emit(cl, LOAD_TILE_BUFFER_GENERAL, load) {
         load.buffer_to_load = zs_buffer_id(zs->format);
         load.address = mf_addr(zs->bo, zs->offset + layer * t->layer_stride);
         load.memory_format = mem_format(zs->tiling);
         load.input_image_format = rt_img_format(zs->format);
         load.height_in_ub_or_stride = zs->tiling == MF_TILING_RASTER ? zs->stride : zs->padded_height_ub;
         load.decimate_mode = job->msaa ? V3D_DECIMATE_MODE_ALL_SAMPLES : V3D_DECIMATE_MODE_SAMPLE_0;
      }
   }
}

static bool
emit_zs_stores(struct mf_job *job, struct mf_cl *cl, uint32_t layer)
{
   bool has_store = false;
   for (unsigned i = 0; i < 2; ++i) {
      const struct mf_zs_target *t = &job->zs[i];
      const struct mf_surface *zs = &t->surf;
      if (!zs->bo || !t->store) continue;
      mf_cl_emit(cl, STORE_TILE_BUFFER_GENERAL, store) {
         store.buffer_to_store = zs_buffer_id(zs->format);
         store.address = mf_addr(zs->bo, zs->offset + layer * t->layer_stride);
         store.clear_buffer_being_stored = false;
         store.output_image_format = rt_img_format(zs->format);
         store.memory_format = mem_format(zs->tiling);
         store.height_in_ub_or_stride = zs->tiling == MF_TILING_RASTER ? zs->stride : zs->padded_height_ub;
         store.decimate_mode = job->msaa ? V3D_DECIMATE_MODE_ALL_SAMPLES : V3D_DECIMATE_MODE_SAMPLE_0;
      }
      has_store = true;
   }
   return has_store;
}

/* Early clear is shared by depth and stencil. When disabled, explicitly
 * reset any aspect that will not be reloaded for the next tile. */
static bool
zs_needs_tile_clear(const struct mf_job *job)
{
   const struct mf_zs_target *z = &job->zs[0], *s = &job->zs[1];
   return (z->load != s->load) || (!z->load && (z->store || s->store));
}

/* Generic tile list of a general pass: per target load / store; of layer 'layer' of a layered
 * pass (each target's memory layer_stride bytes per layer further on) */
static void
emit_general_tile_list(struct mf_job *job, uint32_t layer)
{
   struct mf_cl *cl = &job->indirect;
   mf_cl_align(cl, 32);
   struct mf_addr start = mf_cl_address(cl);
   mf_cl_emit(cl, TILE_COORDINATES_IMPLICIT, coords);
   bool any_unloaded = false;
   for (uint32_t i = 0; i < job->nrt; i++) {
      const struct mf_rt_target *rt = &job->rt[i];
      if (!rt->surf.bo)
         continue;
      if (rt->load != MF_LOAD_LOAD) {
         any_unloaded = true;
         continue;
      }
      const struct mf_surface *s = &rt->surf;
      mf_cl_emit(cl, LOAD_TILE_BUFFER_GENERAL, load) {
         load.buffer_to_load = RENDER_TARGET_0 + i;
         load.address = mf_addr(s->bo, s->offset + layer * rt->layer_stride);
         load.memory_format = mem_format(s->tiling);
         load.input_image_format = rt_img_format(s->format);
         load.r_b_swap = swap_rb(s->format);
         load.height_in_ub_or_stride = s->tiling == MF_TILING_RASTER ? s->stride : s->padded_height_ub;
         /* 4x: all four samples of each pixel (a 2x2 block of the 2x surface) */
         load.decimate_mode = job->msaa ? V3D_DECIMATE_MODE_ALL_SAMPLES : V3D_DECIMATE_MODE_SAMPLE_0;
      }
   }
   emit_zs_loads(job, cl, layer);
   mf_cl_emit(cl, END_OF_LOADS, end);
   if (job->draw_count > 0) {
      mf_cl_emit(cl, PRIM_LIST_FORMAT, fmt) {
         fmt.primitive_type = LIST_TRIANGLES;
      }
      mf_cl_emit(cl, SET_INSTANCEID, set) {
         set.instance_id = 0;
      }
      mf_cl_emit(cl, BRANCH_TO_IMPLICIT_TILE_LIST, branch);
      if (job->counted)
         mf_cl_emit(cl, OCCLUSION_QUERY_COUNTER, counter);
   }
   bool has_store = emit_zs_stores(job, cl, layer);
   for (uint32_t i = 0; i < job->nrt; i++) {
      const struct mf_rt_target *rt = &job->rt[i];
      if (!rt->surf.bo)
         continue;
      /* 4x: the samples (ALL_SAMPLES), and / or the resolve - the average of the four
       * (DECIMATE_MODE_4X), as v3dv stores a subpass's resolve attachments from the same
       * tile buffer (v3dvx_cmd_buffer.c cmd_buffer_render_pass_emit_store) */
      for (int k = 0; k < 2; k++) {
         const struct mf_surface *s = k ? &rt->resolve : &rt->surf;
         if (k ? !job->msaa || !s->bo : !rt->store)
            continue;
         mf_cl_emit(cl, STORE_TILE_BUFFER_GENERAL, store) {
            store.buffer_to_store = RENDER_TARGET_0 + i;
            store.address = mf_addr(s->bo, s->offset + (k ? 0 : layer * rt->layer_stride));
            store.clear_buffer_being_stored = false;
            store.output_image_format = rt_img_format(s->format);
            store.r_b_swap = swap_rb(s->format);
            store.memory_format = mem_format(s->tiling);
            store.height_in_ub_or_stride = s->tiling == MF_TILING_RASTER ? s->stride : s->padded_height_ub;
            store.decimate_mode = k ? V3D_DECIMATE_MODE_4X
                                    : job->msaa ? V3D_DECIMATE_MODE_ALL_SAMPLES : V3D_DECIMATE_MODE_SAMPLE_0;
         }
         has_store = true;
      }
   }
   if (!has_store) {
      mf_cl_emit(cl, STORE_TILE_BUFFER_GENERAL, store) {
         store.buffer_to_store = NONE;
      }
   }
   /* reset the tile buffer to the clear colours for the next tile */
   if (any_unloaded || zs_needs_tile_clear(job))
      mf_cl_emit(cl, CLEAR_RENDER_TARGETS, clear);
   mf_cl_emit(cl, END_OF_TILE_MARKER, end);
   mf_cl_emit(cl, RETURN_FROM_SUB_LIST, ret);

   mf_cl_emit(&job->rcl, START_ADDRESS_OF_GENERIC_TILE_LIST, branch) {
      branch.start = start;
      branch.end = mf_cl_address(cl);
   }
}

static void
emit_generic_tile_list(struct mf_job *job, bool covered)
{
   if (job->general) {
      emit_general_tile_list(job, 0);
      return;
   }
   struct mf_cl *cl = &job->indirect;
   const struct mf_surface *s = &job->color;
   const bool swap = job->has_color && swap_rb(s->format);
   const uint32_t stride_or_ub = job->has_color
      ? (s->tiling == MF_TILING_RASTER ? s->stride : s->padded_height_ub) : 0;

   mf_cl_align(cl, 32);
   struct mf_addr start = mf_cl_address(cl);

   /* V3D 4.x/7.x only need one TILE_COORDINATES_IMPLICIT; END_OF_LOADS
    * switches from loading to rendering. */
   mf_cl_emit(cl, TILE_COORDINATES_IMPLICIT, coords);
   const uint32_t img_fmt = job->has_color ? rt_img_format(s->format) : V3D_OUTPUT_IMAGE_FORMAT_RGBA8;
   if (job->has_color && job->load == MF_LOAD_LOAD && !covered) {
      mf_cl_emit(cl, LOAD_TILE_BUFFER_GENERAL, load) {
         load.buffer_to_load = RENDER_TARGET_0;
         load.address = mf_addr(s->bo, s->offset);
         load.memory_format = mem_format(s->tiling);
         load.input_image_format = img_fmt;
         load.r_b_swap = swap;
         load.height_in_ub_or_stride = stride_or_ub;
         load.decimate_mode = V3D_DECIMATE_MODE_SAMPLE_0;
      }
      if (job->has_color1 && !job->color1_out) {
         const struct mf_surface *s1 = &job->color1;
         mf_cl_emit(cl, LOAD_TILE_BUFFER_GENERAL, load) {
            load.buffer_to_load = RENDER_TARGET_1;
            load.address = mf_addr(s1->bo, s1->offset);
            load.memory_format = mem_format(s1->tiling);
            load.input_image_format = rt_img_format(s1->format);
            load.r_b_swap = false;
            load.height_in_ub_or_stride = s1->tiling == MF_TILING_RASTER ? s1->stride : s1->padded_height_ub;
            load.decimate_mode = V3D_DECIMATE_MODE_SAMPLE_0;
         }
      }
   }
   emit_zs_loads(job, cl, 0);
   mf_cl_emit(cl, END_OF_LOADS, end);

   if (job->draw_count > 0) {
      /* The binner starts out writing tiles assuming triangles. */
      mf_cl_emit(cl, PRIM_LIST_FORMAT, fmt) {
         fmt.primitive_type = LIST_TRIANGLES;
      }
      /* PTB assumes that value to be 0, but hw will not set it. */
      mf_cl_emit(cl, SET_INSTANCEID, set) {
         set.instance_id = 0;
      }
      mf_cl_emit(cl, BRANCH_TO_IMPLICIT_TILE_LIST, branch);
      if (job->counted)
         mf_cl_emit(cl, OCCLUSION_QUERY_COUNTER, counter);
   }

   bool has_store = emit_zs_stores(job, cl, 0);
   if (job->has_color) {
      if (!job->copy_only) {
         mf_cl_emit(cl, STORE_TILE_BUFFER_GENERAL, store) {
            store.buffer_to_store = RENDER_TARGET_0;
            store.address = mf_addr(s->bo, s->offset);
            store.clear_buffer_being_stored = false;
            store.output_image_format = img_fmt;
            store.r_b_swap = swap;
            store.memory_format = mem_format(s->tiling);
            store.height_in_ub_or_stride = stride_or_ub;
            store.decimate_mode = V3D_DECIMATE_MODE_SAMPLE_0;
         }
      }
      has_store = true;
      if (job->has_copy) {
         const struct mf_surface *c = &job->copy;
         mf_cl_emit(cl, STORE_TILE_BUFFER_GENERAL, store) {
            store.buffer_to_store = RENDER_TARGET_0;
            store.address = mf_addr(c->bo, c->offset);
            store.clear_buffer_being_stored = false;
            store.output_image_format = img_fmt;
            store.r_b_swap = swap;
            store.memory_format = mem_format(c->tiling);
            store.height_in_ub_or_stride = c->tiling == MF_TILING_RASTER ? c->stride : c->padded_height_ub;
            store.decimate_mode = V3D_DECIMATE_MODE_SAMPLE_0;
         }
      }
      if (job->has_color1 && (!job->color1_out || job->color1_store)) {
         const struct mf_surface *s1 = &job->color1;
         mf_cl_emit(cl, STORE_TILE_BUFFER_GENERAL, store) {
            store.buffer_to_store = RENDER_TARGET_1;
            store.address = mf_addr(s1->bo, s1->offset);
            store.clear_buffer_being_stored = false;
            store.output_image_format = rt_img_format(s1->format);
            store.r_b_swap = swap_rb(s1->format);
            store.memory_format = mem_format(s1->tiling);
            store.height_in_ub_or_stride = s1->tiling == MF_TILING_RASTER ? s1->stride : s1->padded_height_ub;
            store.decimate_mode = V3D_DECIMATE_MODE_SAMPLE_0;
         }
      }
   }
   if (!has_store) {
      mf_cl_emit(cl, STORE_TILE_BUFFER_GENERAL, store) {
         store.buffer_to_store = NONE;
      }
   }
   if ((job->has_color && job->load != MF_LOAD_LOAD) || zs_needs_tile_clear(job))
      mf_cl_emit(cl, CLEAR_RENDER_TARGETS, clear);
   mf_cl_emit(cl, END_OF_TILE_MARKER, end);
   mf_cl_emit(cl, RETURN_FROM_SUB_LIST, ret);

   mf_cl_emit(&job->rcl, START_ADDRESS_OF_GENERIC_TILE_LIST, branch) {
      branch.start = start;
      branch.end = mf_cl_address(cl);
   }
}

bool
reference_job_end(struct mf_job *job, struct mf_submit_cl *submit)
{
   memset(submit, 0, sizeof(*submit));

   /* BCL epilogue: FLUSH caps the bin lists with a return. */
   uint32_t bcl_start = job->bcl_bo->offset;
   uint32_t bcl_end = bcl_start;
   if (job->draw_count > 0) {
      mf_cl_emit(&job->bcl, FLUSH, flush);
      bcl_end = bcl_start + mf_cl_offset(&job->bcl);
   }

   struct mf_cl *rcl = &job->rcl;
   /* Common config must be the first TILE_RENDERING_MODE_CFG and
    * ZS_CLEAR_VALUES the last. */
   const bool zs_needs_load = job->zs[0].load || job->zs[1].load;
   const bool zs_needs_store = job->zs[0].store || job->zs[1].store;
   mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_COMMON, config) {
      config.early_z_disable = true;
      config.depth_buffer_disable = false;
      if (job->has_zs) {
         config.internal_depth_type = internal_depth_type(job->zs_format);
         config.early_depth_stencil_clear = !zs_needs_load && !zs_needs_store;
      } else {
         config.early_depth_stencil_clear = false;
      }
      config.image_width_pixels = job->width;
      config.image_height_pixels = job->height;
      config.number_of_render_targets = job->general ? (job->nrt ? job->nrt : 1) : (job->has_color1 ? 2 : 1);
      config.multisample_mode_4x = job->msaa;
      config.double_buffer_in_non_ms_mode = false;
      config.log2_tile_width = log2_tile_size(job->tile_w);
      config.log2_tile_height = log2_tile_size(job->tile_h);
   }
   if (job->general) {
      /* every target slot gets a configuration (empty slots a minimal one)
       * so FS output n always lands in tile-buffer target n */
      uint32_t base = 0;
      const uint32_t n = job->nrt ? job->nrt : 1;
      for (uint32_t i = 0; i < n; i++) {
         const struct mf_rt_target *t = i < job->nrt ? &job->rt[i] : NULL;
         const enum mf_format f = t && t->surf.bo ? t->surf.format : MF_FORMAT_RGBA8_UNORM;
         uint32_t type, bpp, bytes, w[4];
         rt_internal(f, &type, &bpp, &bytes);
         rt_clear_words(f, t ? t->clear : (const double[4]){ 0, 0, 0, 0 }, w);
         const uint32_t stride = v3d_compute_rt_row_row_stride_128_bits(job->tile_w, v3d_internal_bpp_words(bpp));
         mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, rt) {
            rt.clear_color_low_bits = w[0];
            rt.internal_bpp = bpp;
            rt.internal_type_and_clamping = rt_type_clamp(f, type);
            rt.stride = stride;
            rt.base_address = base;
            rt.render_target_number = i;
         }
         base += (job->tile_h * stride) / 8;
         if (bpp >= V3D_INTERNAL_BPP_64) {
            mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART2, rt) {
               rt.clear_color_mid_bits = ((uint64_t)w[1]) | (((uint64_t)(w[2] & 0xff)) << 32);
               rt.render_target_number = i;
            }
         }
         if (bpp >= V3D_INTERNAL_BPP_128) {
            mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART3, rt) {
               rt.clear_color_top_bits = (((uint64_t)(w[2] & 0xffffff00)) >> 8) | (((uint64_t)w[3]) << 24);
               rt.render_target_number = i;
            }
         }
      }
   }
   if (!job->general) {
      uint32_t clear_words[4] = { 0 };
      const bool ten_bits = job->has_color && job->color.format == MF_FORMAT_BGR10A2_UNORM;
      const bool is_f16 = ten_bits || (job->has_color && job->color.format == MF_FORMAT_RGBA16F);
      if (ten_bits)
         rt_clear_words(job->color.format, (const double[4]){ job->clear_color[0], job->clear_color[1],
                                                              job->clear_color[2], job->clear_color[3] }, clear_words);
      else if (!is_f16)
         pack_clear_color_rgba8(job->clear_color, clear_words);
      const uint32_t bpp0 = is_f16 ? V3D_INTERNAL_BPP_64 : V3D_INTERNAL_BPP_32;
      const uint32_t stride0 = v3d_compute_rt_row_row_stride_128_bits(job->tile_w, v3d_internal_bpp_words(bpp0));
      mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, rt) {
         rt.clear_color_low_bits = clear_words[0];
         rt.internal_bpp = bpp0;
         rt.internal_type_and_clamping = (job->has_color && job->color.format == MF_FORMAT_R32_UINT)
                                            ? V3D_RENDER_TARGET_TYPE_CLAMP_32UI
                                        : is_f16 ? rt_type_clamp(job->color.format, V3D_INTERNAL_TYPE_16F)
                                                 : V3D_RENDER_TARGET_TYPE_CLAMP_8;
         rt.stride = stride0;
         rt.base_address = 0;
         rt.render_target_number = 0;
      }
      if (is_f16) {
         mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART2, rt) {
            rt.clear_color_mid_bits = clear_words[1];
            rt.render_target_number = 0;
         }
      }
      if (job->has_color1) {
         const uint32_t bpp1 = V3D_INTERNAL_BPP_32;
         const uint32_t stride1 = v3d_compute_rt_row_row_stride_128_bits(job->tile_w, v3d_internal_bpp_words(bpp1));
         mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1, rt) {
            rt.clear_color_low_bits = 0;
            rt.internal_bpp = bpp1;
            rt.internal_type_and_clamping = job->color1.format == MF_FORMAT_R8_UINT ? V3D_RENDER_TARGET_TYPE_CLAMP_8UI
                                                                                     : V3D_RENDER_TARGET_TYPE_CLAMP_8;
            rt.stride = stride1;
            rt.base_address = (job->tile_h * stride0) / 8;
            rt.render_target_number = 1;
         }
      }
   }
   mf_cl_emit(rcl, TILE_RENDERING_MODE_CFG_ZS_CLEAR_VALUES, clear) {
      clear.z_clear_value = job->has_zs ? job->clear_depth : 1.0f;
      clear.stencil_clear_value = job->has_zs ? job->clear_stencil : 0;
   }
   /* Must match TILE_BINNING_MODE_CFG's initial block size (default 64B). */
   mf_cl_emit(rcl, TILE_LIST_INITIAL_BLOCK_SIZE, init) {
      init.use_auto_chained_tile_lists = true;
      init.size_of_first_block_in_chained_tile_lists = TILE_ALLOCATION_BLOCK_SIZE_64B;
   }

   /* emit_render_layer(), layer 0 */
   mf_cl_emit(rcl, MULTICORE_RENDERING_TILE_LIST_SET_BASE, list) {
      list.address = mf_addr(job->tile_alloc, 0);
   }
   uint32_t st_w, st_h, fw, fh;
   supertile_grid(job, &st_w, &st_h, &fw, &fh);
   mf_cl_emit(rcl, MULTICORE_RENDERING_SUPERTILE_CFG, config) {
      config.number_of_bin_tile_lists = 1;
      config.total_frame_width_in_tiles = job->draw_tiles_x;
      config.total_frame_height_in_tiles = job->draw_tiles_y;
      config.supertile_width_in_tiles = st_w;
      config.supertile_height_in_tiles = st_h;
      config.total_frame_width_in_supertiles = fw;
      config.total_frame_height_in_supertiles = fh;
   }

   /* Initial tile-buffer clear + GFXH-1742 workaround (two dummy stores). */
   mf_cl_emit(rcl, TILE_COORDINATES, coords) {
      coords.tile_column_number = 0;
      coords.tile_row_number = 0;
   }
   for (int i = 0; i < 2; i++) {
      if (i > 0)
         mf_cl_emit(rcl, TILE_COORDINATES, coords);
      mf_cl_emit(rcl, END_OF_LOADS, end);
      mf_cl_emit(rcl, STORE_TILE_BUFFER_GENERAL, store) {
         store.buffer_to_store = NONE;
      }
      if (i == 0)
         mf_cl_emit(rcl, CLEAR_RENDER_TARGETS, clear);
      mf_cl_emit(rcl, END_OF_TILE_MARKER, end);
   }
   mf_cl_emit(rcl, FLUSH_VCD_CACHE, flush);

   const bool cover = cover_usable(job);
   if (!cover)
      emit_generic_tile_list(job, false);

   /* supertile range: everything, or only what the draws can touch */
   uint32_t sx0 = 0, sy0 = 0, sx1 = fw, sy1 = fh;
   bool all_load = false;
   if (job->general) {
      all_load = true;
      for (uint32_t i = 0; i < job->nrt; i++) {
         /* a resolve covers the whole target, drawn on or not */
         if (job->rt[i].surf.bo && (job->rt[i].load != MF_LOAD_LOAD || (job->msaa && job->rt[i].resolve.bo))) {
            all_load = false;
            break;
         }
      }
   } else {
      all_load = (job->load == MF_LOAD_LOAD);
   }
   /* Depth/stencil allows bbox clipping when absent, transient (not stored to memory),
    * or loaded from memory (MF_LOAD_LOAD). */
   const bool zs_ok = (!job->zs[0].store || job->zs[0].load) && (!job->zs[1].store || job->zs[1].load);
   if (job->render_bbox_only && all_load && zs_ok) {
      if (job->bb_x1 > job->bb_x0 && job->bb_y1 > job->bb_y0) {
         const uint32_t spw = st_w * job->tile_w, sph = st_h * job->tile_h;
         sx0 = job->bb_x0 / spw;
         sy0 = job->bb_y0 / sph;
         sx1 = DIV_ROUND_UP_U(job->bb_x1, spw);
         sy1 = DIV_ROUND_UP_U(job->bb_y1, sph);
         if (sx1 > fw) sx1 = fw;
         if (sy1 > fh) sy1 = fh;
      } else {
         sx1 = sx0 + 1; /* nothing drawn: one supertile keeps the RCL well-formed */
         sy1 = sy0 + 1;
      }
   }
   /* layer 0's tile list was set up above; a layered pass renders each further layer from
    * its own tile lists (64 bytes per tile and layer: v3dvx_cmd_buffer.c
    * cmd_buffer_emit_render_pass_layer_rcl) with its own generic tile list */
   const uint32_t nlayers = job->general && job->layers > 1 ? job->layers : 1;
   uint32_t ncover = 0;
   /* tilecover: the touched supertiles, first the ones that need their old contents, then the
    * overwritten ones with a tile list that does not load. Each group gets its own tile list base and
    * generic list, the sequence a layered pass already uses. */
   for (int covered = 0; cover && covered < 2; covered++) {
      bool first = true;
      for (uint32_t b = 0; b < fw * fh; b++) {
         const uint32_t bit = 1u << (b % 32);
         if (!(job->cover_touch[b / 32] & bit) || !!(job->cover_full[b / 32] & bit) != covered)
            continue;
         if (first) {
            if (ncover)
               mf_cl_emit(rcl, MULTICORE_RENDERING_TILE_LIST_SET_BASE, list) {
                  list.address = mf_addr(job->tile_alloc, 0);
               }
            emit_generic_tile_list(job, covered);
            first = false;
         }
         mf_cl_emit(rcl, SUPERTILE_COORDINATES, coords) {
            coords.column_number_in_supertiles = b % fw;
            coords.row_number_in_supertiles = b / fw;
         }
         ncover++;
      }
   }
   if (cover && !ncover)
      emit_generic_tile_list(job, false); /* nothing to draw: the single supertile below */
   /* General passes keep their normal load/store list. Only skip coordinates
    * when every draw supplied a conservative mask for the same attachment. */
   const bool sparse = job->general && job->tile_cover && job->render_bbox_only && all_load &&
                       !job->has_zs && !job->msaa && nlayers == 1 && job->nrt == 1 &&
                       job->draw_count && job->cover_draws == job->draw_count;
   uint32_t emitted = 0, left = fw, top = fh, right = 0, bottom = 0;
   for (uint32_t l = 0; l < nlayers && !ncover; l++) {
      if (l) {
         mf_cl_emit(rcl, MULTICORE_RENDERING_TILE_LIST_SET_BASE, list) {
            list.address = mf_addr(job->tile_alloc, 64 * l * job->draw_tiles_x * job->draw_tiles_y);
         }
         emit_general_tile_list(job, l);
      }
      for (uint32_t y = sy0; y < sy1; y++) {
         for (uint32_t x = sx0; x < sx1; x++) {
            if (sparse) {
               const uint32_t b = y * fw + x;
               if (!(job->cover_touch[b / 32] & (1u << (b % 32))))
                  continue;
               if (x < left) left = x;
               if (y < top) top = y;
               if (x + 1 > right) right = x + 1;
               if (y + 1 > bottom) bottom = y + 1;
               ++emitted;
            }
            mf_cl_emit(rcl, SUPERTILE_COORDINATES, coords) {
               coords.column_number_in_supertiles = x;
               coords.row_number_in_supertiles = y;
            }
         }
      }
   }
   if (sparse) {
      if (emitted) {
         sx0 = left; sy0 = top; sx1 = right; sy1 = bottom;
      } else {
         /* Even a fully clipped job needs one coordinate. */
         mf_cl_emit(rcl, SUPERTILE_COORDINATES, coords) {
            coords.column_number_in_supertiles = sx0;
            coords.row_number_in_supertiles = sy0;
         }
         sx1 = sx0 + 1; sy1 = sy0 + 1;
      }
   }
   mf_cl_emit(rcl, END_OF_RENDERING, end);

   if (job->failed)
      return false;

   job->store_bounds = (struct mf_rect){0};
   if (job->general && job->render_bbox_only && all_load && !cover && nlayers == 1 &&
       sx0 < sx1 && sy0 < sy1) {
      const uint32_t w = st_w * job->tile_w, h = st_h * job->tile_h;
      job->store_bounds = (struct mf_rect){
         sx0 * w, sy0 * h,
         sx1 * w < job->width ? sx1 * w : job->width,
         sy1 * h < job->height ? sy1 * h : job->height,
      };
   }
   job->perf_st_emit = ncover ? ncover : emitted ? emitted : (sx1 - sx0) * (sy1 - sy0) * nlayers;
   job->perf_st_grid = fw * fh * nlayers;
   return reference_finish_submission(job, submit, bcl_start, bcl_end);
}
