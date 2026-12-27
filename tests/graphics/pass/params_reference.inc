/* Original parameter packing at dc83be0. The deterministic pitch query
 * distinguishes the stencil UIF layout from its ordinary raster pitch. */
#define PARAM_GRID 0
#define PARAM_TEX 16
#define CS_PARAM_IB 272
#define CS_PARAM_TEX_MIP 288
#define CS_PARAM_TEX_LAYERS 4128
#define RP_PARAM_BASE_VERTEX 0
#define RP_MIP_TABLE 768
#define RP_MIP_SLOT_BYTES 256
#define RP_PARAM_BYTES 528

static uint32_t
uif_param(const struct mfcs_texture *t)
{
   return t->pixel_format == 253 ? (0x80000000u | t->height) : t->pitch;
}

static void
reference_compute(uint32_t *pw, const uint32_t grid[3], uint32_t width, uint32_t height,
                  uint32_t used_tex, const struct mfcs_texture *textures)
{
   memcpy(&pw[PARAM_GRID / 4], grid, 3 * sizeof(uint32_t));
   pw[CS_PARAM_IB / 4 + 0] = width;
   pw[CS_PARAM_IB / 4 + 1] = height;
   for (unsigned t = 0; t < MFCS_MAX_TEXTURES; t++) {
      if (!(used_tex & (1u << t)))
         continue;
      const struct mfcs_texture *bt = &textures[t];
      const uint32_t lvls = bt->levels > 1 ? (bt->levels < MFCS_MAX_LEVELS ? bt->levels : MFCS_MAX_LEVELS) : 1;
      pw[(PARAM_TEX + 16 * t) / 4 + 0] = bt->width;
      pw[(PARAM_TEX + 16 * t) / 4 + 1] = bt->height;
      pw[(PARAM_TEX + 16 * t) / 4 + 2] = uif_param(bt);
      pw[(PARAM_TEX + 16 * t) / 4 + 3] = bt->pixel_format == 543 ? 0 : lvls - 1u;
      pw[(CS_PARAM_TEX_LAYERS + 16 * t) / 4] = bt->layers > 1 ? bt->layers : 1;
      for (uint32_t l = 0; l < MFCS_MAX_LEVELS; l++) {
         const uint32_t cl = l < lvls ? l : lvls - 1u;
         const uint32_t lw = bt->width >> cl ? bt->width >> cl : 1;
         const uint32_t lh = bt->height >> cl ? bt->height >> cl : 1;
         const uint32_t lp = cl == 0 ? bt->pitch : bt->level_pitch[cl];
         const uint32_t lo = cl == 0 ? 0 : (bt->level_offset[cl] >= bt->offset ? bt->level_offset[cl] - bt->offset : 0);
         uint32_t *mp = &pw[(CS_PARAM_TEX_MIP + (t * MFCS_MAX_LEVELS + l) * 16) / 4];
         mp[0] = lw;
         mp[1] = lh;
         mp[2] = lp;
         mp[3] = lo;
      }
   }
}

static uint32_t
reference_render(uint32_t *pw, int32_t base_vertex, uint32_t mip_used,
                 const struct mfcs_texture *vs, const struct mfcs_texture *fs)
{
   const uint32_t nslots = mip_used ? 32u - (uint32_t)__builtin_clz(mip_used) : 0;
   const uint32_t pbytes = nslots ? RP_MIP_TABLE + nslots * RP_MIP_SLOT_BYTES : RP_PARAM_BYTES;
   pw[RP_PARAM_BASE_VERTEX / 4] = (uint32_t)base_vertex;
   for (unsigned t = 0; t < MFCS_MAX_TEXTURES; t++) {
      const struct mfcs_texture *vt = &vs[t], *ft = &fs[t];
      pw[(PARAM_TEX + 16 * t) / 4 + 0] = vt->width;
      pw[(PARAM_TEX + 16 * t) / 4 + 1] = vt->height;
      pw[(PARAM_TEX + 16 * t) / 4 + 2] = uif_param(vt);
      pw[(PARAM_TEX + 16 * t) / 4 + 3] = vt->layers > 1 ? vt->layers : 1;
      pw[(PARAM_TEX + 16 * (MFCS_MAX_TEXTURES + t)) / 4 + 0] = ft->width;
      pw[(PARAM_TEX + 16 * (MFCS_MAX_TEXTURES + t)) / 4 + 1] = ft->height;
      pw[(PARAM_TEX + 16 * (MFCS_MAX_TEXTURES + t)) / 4 + 2] = uif_param(ft);
      pw[(PARAM_TEX + 16 * (MFCS_MAX_TEXTURES + t)) / 4 + 3] = ft->layers > 1 ? ft->layers : 1;
   }
   for (uint32_t sl = 0; sl < nslots; sl++) {
      if (!(mip_used & (1u << sl)))
         continue;
      const struct mfcs_texture *bt = sl < MFCS_MAX_TEXTURES ? &fs[sl]
                                                             : &vs[sl - MFCS_MAX_TEXTURES];
      if (!bt->handle)
         continue;   /* unbound: zeros (reads of it are zero) */
      const uint32_t lvls = bt->levels > 1 ? (bt->levels < MFCS_MAX_LEVELS ? bt->levels : MFCS_MAX_LEVELS) : 1;
      uint32_t *mt = &pw[(RP_MIP_TABLE + sl * RP_MIP_SLOT_BYTES) / 4];
      for (uint32_t l = 0; l < MFCS_MAX_LEVELS; l++) {
         const uint32_t cl = l < lvls ? l : lvls - 1u;
         mt[l * 4 + 0] = bt->width >> cl ? bt->width >> cl : 1;
         mt[l * 4 + 1] = bt->height >> cl ? bt->height >> cl : 1;
         mt[l * 4 + 2] = cl == 0 ? uif_param(bt) : bt->level_pitch[cl];
         mt[l * 4 + 3] = cl == 0 ? 0 : (bt->level_offset[cl] >= bt->offset ? bt->level_offset[cl] - bt->offset : 0);
      }
      mt[15 * 4] = lvls - 1u;
   }
   return pbytes;
}
