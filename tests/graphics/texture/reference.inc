/* Original graphics/compiler/mfcs.c helpers at 2bcf1b8. The table uses
 * only the original prefix of fmt_desc. Rust adds the derived fields. */
static const struct fmt_desc k_formats[] = {
   { 1, F_A8, 1, 0, 1 },       { 10, F_R8, 1, 0, 0 },     { 11, F_R8, 1, 1, 0 },
   { 20, F_R16UN, 2, 0, 0 },   { 25, F_R16F, 2, 0, 0 },   { 30, F_RG8, 2, 0, 0 },
   { 31, F_RG8, 2, 1, 0 },     { 55, F_R32F, 4, 0, 0 },   { 60, F_RG16UN, 4, 0, 0 },
   { 63, F_RG16UI, 4, 0, 0 },
   { 194, F_ASTC, 16, 1, 1 },  { 212, F_ASTC, 16, 0, 1 },
   { 65, F_RG16F, 4, 0, 0 },   { 70, F_RGBA8, 4, 0, 1 },  { 71, F_RGBA8, 4, 1, 1 },
   { 80, F_BGRA8, 4, 0, 1 },   { 81, F_BGRA8, 4, 1, 1 },  { 90, F_RGB10A2, 4, 0, 1 },
   { 105, F_RG32F, 8, 0, 0 },  { 110, F_RGBA16UN, 8, 0, 1 }, { 115, F_RGBA16F, 8, 0, 1 },
   { 125, F_RGBA32F, 16, 0, 1 },
   { 240, F_GBGR422, 2, 0, 0 }, { 241, F_BGRG422, 2, 0, 0 }, { 53, F_R32UI, 4, 0, 0 },
   { 252, F_D32F, 4, 0, 0 },   { 250, F_D16, 2, 0, 0 },
   /* Append formats here to keep indices in existing variant keys stable. */
   { 13, F_INT, 1, 0, 0, 1, 8, 0 },    { 14, F_INT, 1, 0, 0, 1, 8, 1 },
   { 23, F_INT, 2, 0, 0, 1, 16, 0 },   { 24, F_INT, 2, 0, 0, 1, 16, 1 },
   { 33, F_INT, 2, 0, 0, 2, 8, 0 },    { 34, F_INT, 2, 0, 0, 2, 8, 1 },
   { 54, F_INT, 4, 0, 0, 1, 32, 1 },   { 64, F_INT, 4, 0, 0, 2, 16, 1 },
   { 73, F_INT, 4, 0, 1, 4, 8, 0 },    { 74, F_INT, 4, 0, 1, 4, 8, 1 },
   { 103, F_INT, 8, 0, 0, 2, 32, 0 },  { 104, F_INT, 8, 0, 0, 2, 32, 1 },
   { 113, F_INT, 8, 0, 1, 4, 16, 0 },  { 114, F_INT, 8, 0, 1, 4, 16, 1 },
   { 123, F_INT, 16, 0, 1, 4, 32, 0 }, { 124, F_INT, 16, 0, 1, 4, 32, 1 },
   { 94, F_RGB10A2, 4, 0, 1 },         { 92, F_RG11B10F, 4, 0, 0 },
   { 186, F_ASTC, 16, 1, 1 }, { 187, F_ASTC, 16, 1, 1 }, { 188, F_ASTC, 16, 1, 1 }, { 189, F_ASTC, 16, 1, 1 },
   { 190, F_ASTC, 16, 1, 1 }, { 192, F_ASTC, 16, 1, 1 }, { 193, F_ASTC, 16, 1, 1 }, { 195, F_ASTC, 16, 1, 1 },
   { 196, F_ASTC, 16, 1, 1 }, { 197, F_ASTC, 16, 1, 1 }, { 198, F_ASTC, 16, 1, 1 }, { 199, F_ASTC, 16, 1, 1 },
   { 200, F_ASTC, 16, 1, 1 }, { 204, F_ASTC, 16, 0, 1 }, { 205, F_ASTC, 16, 0, 1 }, { 206, F_ASTC, 16, 0, 1 },
   { 207, F_ASTC, 16, 0, 1 }, { 208, F_ASTC, 16, 0, 1 }, { 210, F_ASTC, 16, 0, 1 }, { 211, F_ASTC, 16, 0, 1 },
   { 213, F_ASTC, 16, 0, 1 }, { 214, F_ASTC, 16, 0, 1 }, { 215, F_ASTC, 16, 0, 1 }, { 216, F_ASTC, 16, 0, 1 },
   { 217, F_ASTC, 16, 0, 1 }, { 218, F_ASTC, 16, 0, 1 },
   { 12, F_SNORM, 1, 0, 0, 1, 8 },     { 32, F_SNORM, 2, 0, 0, 2, 8 },   { 72, F_SNORM, 4, 0, 1, 4, 8 },
   { 22, F_SNORM, 2, 0, 0, 1, 16 },    { 62, F_SNORM, 4, 0, 0, 2, 16 },  { 112, F_SNORM, 8, 0, 1, 4, 16 },
   { 93, F_RGB9E5, 4, 0, 0 },
   { 40, F_PACKED16, 2, 0, 0 }, { 41, F_PACKED16, 2, 0, 1 }, { 42, F_PACKED16, 2, 0, 1 }, { 43, F_PACKED16, 2, 0, 1 },
   { 130, F_BC, 8, 0, 1, 1 },   { 131, F_BC, 8, 1, 1, 1 },  { 132, F_BC, 16, 0, 1, 2 },  { 133, F_BC, 16, 1, 1, 2 },
   { 134, F_BC, 16, 0, 1, 3 },  { 135, F_BC, 16, 1, 1, 3 }, { 140, F_BC, 8, 0, 0, 4 },   { 141, F_BC, 8, 0, 0, 4, 0, 1 },
   { 142, F_BC, 16, 0, 0, 5 },  { 143, F_BC, 16, 0, 0, 5, 0, 1 },
   { 91, F_RGB10A2UI, 4, 0, 1 },         { 253, F_S8, 1, 0, 0 },
   { 170, F_ETC, 8, 0, 0, 6 },  { 172, F_ETC, 8, 0, 0, 7 },  { 174, F_ETC, 16, 0, 0, 8 }, { 176, F_ETC, 16, 0, 0, 9 },
   { 178, F_ETC, 16, 0, 1, 4 }, { 179, F_ETC, 16, 1, 1, 5 }, { 180, F_ETC, 8, 0, 0, 0 },  { 181, F_ETC, 8, 1, 0, 1 },
   { 182, F_ETC, 8, 0, 1, 2 },  { 183, F_ETC, 8, 1, 1, 3 },
   { 543, F_X420, 2, 0, 0 },
};

static bool
fmt_is_subsampled(const struct fmt_desc *f)
{
   return f && (f->id == F_GBGR422 || f->id == F_BGRG422 || f->id == F_X420);
}

static bool
fmt_is_int(const struct fmt_desc *f)
{
   return f && (f->id == F_INT || f->id == F_RG16UI || f->id == F_R32UI || f->id == F_RGB10A2UI || f->id == F_S8);
}

/* its blocks are only read by the TMU, in 2D textures */
static bool
fmt_is_tmu_only(const struct fmt_desc *f)
{
   return f && (f->id == F_ASTC || f->id == F_ETC);
}

static const struct fmt_desc *
fmt_lookup(uint32_t mtl)
{
   for (unsigned i = 0; i < sizeof(k_formats) / sizeof(k_formats[0]); i++)
      if (k_formats[i].mtl == mtl)
         return &k_formats[i];
   return NULL;
}

/* MTLPixelFormatASTC_4x4_sRGB (186) .. 12x12_sRGB and ASTC_4x4_LDR (204) .. 12x12_LDR list the
 * block sizes in V3D's order, with one number left out after 6x6. */
static enum mf_format
astc_format(const struct fmt_desc *f)
{
   const unsigned i = f->mtl - (f->srgb ? 186 : 204);
   return (f->srgb ? MF_FORMAT_ASTC_4X4_SRGB : MF_FORMAT_ASTC_4X4) + i - (i > 5);
}

/* The bits of F_PACKED16's red, green, blue and alpha: each one's first bit and their number */
static const uint8_t (*
packed16_bits(const struct fmt_desc *f))[2]
{
   static const uint8_t bits[4][4][2] = {
      { { 11, 5 }, { 5, 6 }, { 0, 5 }, { 0, 0 } }, { { 11, 5 }, { 6, 5 }, { 1, 5 }, { 0, 1 } },
      { { 12, 4 }, { 8, 4 }, { 4, 4 }, { 0, 4 } }, { { 10, 5 }, { 5, 5 }, { 0, 5 }, { 15, 1 } },
   };
   return bits[f->mtl - 40];
}

#define SMP_LOD_ONE 256u
#define SMP_LOD_TOP 0xfffu   /* 15.996: V3D's largest; textures have at most 15 levels */
static uint16_t
smp_lod_q(float l)
{
   if (!(l > 0.0f))
      return 0;   /* negative and NaN: 0 (LODs below 0 select level 0 like 0 does) */
   const float q = l * SMP_LOD_ONE + 0.5f;
   return q >= (float)SMP_LOD_TOP ? SMP_LOD_TOP : (uint16_t)q;
}
/* clamps [lo, hi] into a key; Apple applies the minimum then the maximum, so hi wins over a
 * larger lo (r2u/lod.m: lodMinClamp 3, lodMaxClamp 1 samples level 1) */
static void
smp_key_lod(struct sampler_key *k, float lo, float hi, unsigned aniso)
{
   const uint16_t qh = smp_lod_q(hi), ql = smp_lod_q(lo);
   k->lod_min = ql < qh ? ql : qh;
   k->lod_max_c = (uint16_t)(SMP_LOD_TOP - qh);
   k->aniso = (uint8_t)(aniso > 16 ? 16 : aniso > 1 ? aniso : 0);
}
static void
smp_key_from(struct sampler_key *k, const struct mfcs_sampler *bs)
{
   if (bs->lod_clamp)
      smp_key_lod(k, bs->lod_min, bs->lod_max, bs->max_aniso);
   else
      smp_key_lod(k, 0.0f, 1e9f, bs->max_aniso);
}
/* The TMU filters RGB10A2 and 16-bit float textures at half precision even with
 * a 32-bit result. Use the memory path when rounding would propagate through mip levels. */
static bool
tmu_inexact_format(const struct fmt_desc *f)
{
   return f && (f->id == F_RGB10A2 || f->id == F_RGBA16F || f->id == F_RG16F || f->id == F_R16F ||
                f->id == F_RG11B10F);
}

/* TMU texture type for a format: mf_format, channel swizzle (V3D values),
 * 32-bit return (no filtering of 32-bit floats on V3D). 0 = memory path. */
static int
tmu_format(const struct fmt_desc *f, enum mf_format *mf, uint8_t sw[4], bool *is32)
{
   enum { Z = 0, O = 1, R = 2, G = 3, B = 4, A = 5 };
   const uint8_t rgba[4] = { R, G, B, A }, rg[4] = { R, G, Z, O }, r[4] = { R, Z, Z, O }, a8[4] = { Z, Z, Z, R },
                 rgb[4] = { R, G, B, O };
   const uint8_t *s = rgba;
   *is32 = false;
   switch (f->id) {
   case F_ASTC:     *mf = astc_format(f); break;
   case F_ETC:
      *mf = MF_FORMAT_ETC2_RGB8 + f->nc;
      s = f->nc < 2 ? rgb : f->nc < 6 ? rgba : f->nc < 8 ? r : rg;
      break;
   case F_RGBA8:    *mf = f->srgb ? MF_FORMAT_RGBA8_SRGB : MF_FORMAT_RGBA8_UNORM; break;
   case F_BGRA8:    *mf = f->srgb ? MF_FORMAT_BGRA8_SRGB : MF_FORMAT_BGRA8_UNORM; break;
   case F_R8:       if (f->srgb) return 0; *mf = MF_FORMAT_R8_UNORM; s = r; break;
   case F_A8:       *mf = MF_FORMAT_R8_UNORM; s = a8; break;
   case F_RG8:      if (f->srgb) return 0; *mf = MF_FORMAT_RG8_UNORM; s = rg; break;
   case F_RGBA16F:  *mf = MF_FORMAT_RGBA16F; break;
   case F_RG16F:    *mf = MF_FORMAT_RG16F; s = rg; break;
   case F_R16F:     *mf = MF_FORMAT_R16F; s = r; break;
   case F_RGB10A2:  *mf = f->mtl == 94 ? MF_FORMAT_BGR10A2_UNORM : MF_FORMAT_RGB10A2_UNORM; break;
   case F_RG11B10F: *mf = MF_FORMAT_RG11B10F; s = rgb; break;
   case F_RGB9E5:   *mf = MF_FORMAT_RGB9E5; s = rgb; break;
   case F_PACKED16:
      *mf = f->mtl == 40 ? MF_FORMAT_RGB565 : f->mtl == 41 ? MF_FORMAT_RGB5A1
          : f->mtl == 42 ? MF_FORMAT_RGBA4 : MF_FORMAT_BGR5A1;
      s = f->mtl == 40 ? rgb : rgba;
      break;
   case F_BC:
      if (f->nc > 3)
         return 0;
      *mf = MF_FORMAT_BC1 + (f->nc - 1) * 2 + f->srgb;
      break;
   case F_SNORM:
      if (f->bits != 8)
         return 0;
      *mf = f->nc == 1 ? MF_FORMAT_R8_SNORM : f->nc == 2 ? MF_FORMAT_RG8_SNORM : MF_FORMAT_RGBA8_SNORM;
      s = f->nc == 1 ? r : f->nc == 2 ? rg : rgba;
      break;
   case F_RGBA32F:  *mf = MF_FORMAT_RGBA32F; *is32 = true; break;
   case F_RG32F:    *mf = MF_FORMAT_RG32F; *is32 = true; s = rg; break;
   case F_R32F:     *mf = MF_FORMAT_R32F; *is32 = true; s = r; break;
   default:         return 0;
   }
   memcpy(sw, s, 4);
   return 1;
}

static uint32_t
swz_norm(uint32_t s)
{
   if (!s || s == MFCS_SWIZZLE_IDENTITY)
      return 0;
   for (int c = 0; c < 4; c++)
      if (((s >> (8 * c)) & 0xffu) > 5u)
         return 0xffffffffu;
   return s;
}

/* The TMU texture state's channel selects (V3D values, which are MTLTextureSwizzle's: 0 zero,
 * 1 one, 2..5 the format's red..alpha) with a texture swizzle 'app' (swz_norm) on top: channel c
 * returns the constant or the format channel the texture's swizzle names - what Metal returns. */
static void
swz_compose(uint8_t sw[4], uint32_t app)
{
   if (!app)
      return;
   uint8_t f[4];
   memcpy(f, sw, 4);
   for (int c = 0; c < 4; c++) {
      const uint8_t s = (uint8_t)(app >> (8 * c));
      sw[c] = s < 2 ? s : f[s - 2];
   }
}

/* AIR constexpr sampler bits (as the Metal compiler packs them). */
static void
decode_inline_sampler(uint64_t bits, struct sampler_key *k)
{
   static const uint8_t addr[8] = { MFCS_ADDR_CLAMP_ZERO, MFCS_ADDR_CLAMP_EDGE, MFCS_ADDR_REPEAT,
                                    MFCS_ADDR_MIRROR_REPEAT, MFCS_ADDR_CLAMP_BORDER, MFCS_ADDR_MIRROR_CLAMP_EDGE,
                                    MFCS_ADDR_CLAMP_EDGE, MFCS_ADDR_CLAMP_EDGE };
   k->used = 1;
   k->addr_s = addr[bits & 7];
   k->addr_t = addr[(bits >> 3) & 7];
   k->mag_linear = (bits >> 9) & 1;
   k->min_linear = (bits >> 11) & 1;
   k->normalized = !((bits >> 15) & 1);
   k->border = (bits >> 56) & 3;
   k->addr_r = addr[(bits >> 6) & 7];
   /* compare_func (bits 16-19, measured with the host Mac's Metal compiler: 1 less, 2 less_equal,
    * 3 greater, 4 greater_equal, 5 equal, 6 not_equal, 7 always, 8 never = the default) as
    * MTLCompareFunction (0 never, 1 less, 2 equal, 3 less_equal, 4 greater, 5 not_equal,
    * 6 greater_equal, 7 always) */
   static const uint8_t cmp[16] = { 0, 1, 3, 4, 6, 2, 5, 7, 0 };
   k->compare = cmp[(bits >> 16) & 15];
   /* MTLSamplerMipFilter: QuartzCore's variable_blur_downsample (explicit integer LOD) has 1,
    * glass_background_* (LOD log2 of the blur radius) 2 */
   k->mip = (bits >> 13) & 3;
   /* max_anisotropy(n) is n - 1 in bits 20-23, lod_clamp(min, max) half floats in bits 24-39 and
    * 40-55 (measured with the host Mac's Metal compiler: defaults 1, 0 and 65504) */
   smp_key_lod(k, _mesa_half_to_float((uint16_t)(bits >> 24)), _mesa_half_to_float((uint16_t)(bits >> 40)),
               (unsigned)((bits >> 20) & 15) + 1);
}

static enum mf_format
rp_rt_format(uint32_t mtl, bool *ok)
{
   *ok = true;
   switch (mtl) {
   case 70:  return MF_FORMAT_RGBA8_UNORM;
   case 71:  return MF_FORMAT_RGBA8_SRGB;
   case 80:  return MF_FORMAT_BGRA8_UNORM;
   case 81:  return MF_FORMAT_BGRA8_SRGB;
   case 115: return MF_FORMAT_RGBA16F;
   case 554: return MF_FORMAT_BGR10_XR;
   case 63:  return MF_FORMAT_RG16_UINT;
   case 65:  return MF_FORMAT_RG16F;
   case 25:  return MF_FORMAT_R16F;
   case 125: return MF_FORMAT_RGBA32F;
   case 105: return MF_FORMAT_RG32F;
   case 55:  return MF_FORMAT_R32F;
   case 10:  return MF_FORMAT_R8_UNORM;
   case 30:  return MF_FORMAT_RG8_UNORM;
   case 90:  return MF_FORMAT_RGB10A2_UNORM;
   case 94:  return MF_FORMAT_BGR10A2_UNORM;
   case 92:  return MF_FORMAT_RG11B10F;
   case 93:  return MF_FORMAT_RGB9E5;
   case 40:  return MF_FORMAT_RGB565;
   case 41:  return MF_FORMAT_RGB5A1;
   case 42:  return MF_FORMAT_RGBA4;
   case 43:  return MF_FORMAT_BGR5A1;
   case 53:  return MF_FORMAT_R32_UINT;
   case 13:  return MF_FORMAT_R8_UINT;
   case 14:  return MF_FORMAT_R8_SINT;
   case 23:  return MF_FORMAT_R16_UINT;
   case 24:  return MF_FORMAT_R16_SINT;
   case 33:  return MF_FORMAT_RG8_UINT;
   case 34:  return MF_FORMAT_RG8_SINT;
   case 54:  return MF_FORMAT_R32_SINT;
   case 64:  return MF_FORMAT_RG16_SINT;
   case 73:  return MF_FORMAT_RGBA8_UINT;
   case 74:  return MF_FORMAT_RGBA8_SINT;
   case 91:  return MF_FORMAT_RGB10A2_UINT;
   case 103: return MF_FORMAT_RG32_UINT;
   case 104: return MF_FORMAT_RG32_SINT;
   case 113: return MF_FORMAT_RGBA16_UINT;
   case 114: return MF_FORMAT_RGBA16_SINT;
   case 123: return MF_FORMAT_RGBA32_UINT;
   case 124: return MF_FORMAT_RGBA32_SINT;
   case 20:  return MF_FORMAT_R16_UNORM;
   case 60:  return MF_FORMAT_RG16_UNORM;
   case 110: return MF_FORMAT_RGBA16_UNORM;
   case 12:  return MF_FORMAT_R8_SNORM;
   case 32:  return MF_FORMAT_RG8_SNORM;
   case 72:  return MF_FORMAT_RGBA8_SNORM;
   case 22:  return MF_FORMAT_R16_SNORM;
   case 62:  return MF_FORMAT_RG16_SNORM;
   case 112: return MF_FORMAT_RGBA16_SNORM;
   default:  *ok = false; return MF_FORMAT_RGBA8_UNORM;
   }
}

/* V3D 7.1 SAMPLER_STATE values (v3d_packet.xml: Wrap Mode, Border Color Mode) */
enum { RP_WRAP_REPEAT = 0, RP_WRAP_CLAMP = 1, RP_WRAP_MIRROR = 2, RP_WRAP_BORDER = 3, RP_WRAP_MIRROR_ONCE = 4 };
enum { RP_BORDER_0000 = 0, RP_BORDER_0001 = 1, RP_BORDER_1111 = 2 };

/* Metal sampler -> V3D sampler state of a texture binding */
static void
rp_sampler_state(struct mf_texture_binding *tb, const struct sampler_key *k)
{
   static const uint8_t wrap[6] = { RP_WRAP_CLAMP, RP_WRAP_MIRROR_ONCE, RP_WRAP_REPEAT,
                                    RP_WRAP_MIRROR, RP_WRAP_BORDER, RP_WRAP_BORDER };
   static const uint8_t border[3] = { RP_BORDER_0000, RP_BORDER_0001, RP_BORDER_1111 };
   tb->sampler_explicit = true;
   tb->min_linear = k ? k->min_linear : 0;
   tb->mag_linear = k ? k->mag_linear : 0;
   tb->wrap_s = k && k->addr_s < 6 ? wrap[k->addr_s] : RP_WRAP_CLAMP;
   tb->wrap_t = k && k->addr_t < 6 ? wrap[k->addr_t] : RP_WRAP_CLAMP;
   tb->border = k && (k->addr_s == MFCS_ADDR_CLAMP_BORDER || k->addr_t == MFCS_ADDR_CLAMP_BORDER) && k->border < 3
                   ? border[k->border] : RP_BORDER_0000;
   tb->mip_filter = k ? (k->mip < 3 ? k->mip : 0) : 1;
   tb->min_lod = k ? k->lod_min : 0;
   tb->max_lod = (uint16_t)(k ? SMP_LOD_TOP - k->lod_max_c : SMP_LOD_TOP);
   tb->max_aniso = k ? k->aniso : 0;
}

/* Fragment textures the TMU samples only need their return size in the shader:
 * the format, swizzle and filtering are texture/sampler state. Key them by
 * class so one compiled variant serves every such format and sampler. */
static void
rp_canonical_key(const struct mfrp_pipeline *p, struct rp_key *key)
{
   const struct fmt_desc *rgba16f = fmt_lookup(115);
   /* Memory sampling compiles the format, swizzle and sampler into the shader.
    * Retain full keys for these bindings, including unsupported TMU formats and linear float32 reads. */
   uint32_t mem_tex = 0, mem_smp = 0;
   for (unsigned t = 0; t < MFCS_MAX_TEXTURES; t++) {
      if (!(p->fs.tmu_tex_mask & (1u << t)) || !key->fs_tex[t])
         continue;
      enum mf_format mf;
      uint8_t sw[4];
      bool is32, linear = false;
      for (unsigned s = 0; s < MFCS_MAX_SAMPLERS; s++)
         if ((p->fs.tmu_tex_smp[t] & (1u << s)) && (key->fs_smp[s].min_linear || key->fs_smp[s].mag_linear))
            linear = true;
      /* Retain exact format, swizzle and any shared sampler for raster reads. */
      if ((key->raster_fragment_mask & (1u << t)) ||
          !tmu_format(&k_formats[key->fs_tex[t] - 1], &mf, sw, &is32) || (is32 && linear)) {
         mem_tex |= 1u << t;
         mem_smp |= p->fs.tmu_tex_smp[t];
      }
   }
   for (unsigned t = 0; t < MFCS_MAX_TEXTURES; t++) {
      if (!(p->fs.tmu_tex_mask & (1u << t)) || !key->fs_tex[t] || (mem_tex & (1u << t)))
         continue;
      const struct fmt_desc *f = &k_formats[key->fs_tex[t] - 1];
      enum mf_format mf;
      uint8_t sw[4];
      bool is32;
      if (tmu_format(f, &mf, sw, &is32))
         key->fs_swz[t] = 0;   /* every access goes to the TMU: the swizzle is texture state (swz_compose) */
      if (tmu_format(f, &mf, sw, &is32) && !is32)
         key->fs_tex[t] = (uint8_t)(rgba16f - k_formats + 1);
   }
   for (unsigned s = 0; s < MFCS_MAX_SAMPLERS; s++) {
      if (!(p->fs.tmu_smp_mask & (1u << s)) || (mem_smp & (1u << s)))
         continue;
      /* 32-bit float textures are refused linear filtering at compile time */
      bool used_32 = false;
      for (unsigned t = 0; t < MFCS_MAX_TEXTURES; t++)
         if (key->fs_tex[t] && k_formats[key->fs_tex[t] - 1].bpp >= 4 && (p->fs.tmu_tex_mask & (1u << t))) {
            enum mf_format mf;
            uint8_t sw[4];
            bool is32;
            if (tmu_format(&k_formats[key->fs_tex[t] - 1], &mf, sw, &is32) && is32)
               used_32 = true;
         }
      struct sampler_key *k = &key->fs_smp[s];
      /* The filter controls subtexel rounding. Explicit LODs also need the mip filter
       * and clamps to determine the texel size at the sampled level. */
      (void)used_32;
      const struct sampler_key c = { .used = k->used, .normalized = k->normalized,
                                     .min_linear = k->min_linear, .mag_linear = k->mag_linear,
                                     .mip = k->mip, .lod_min = k->lod_min, .lod_max_c = k->lod_max_c };
      *k = c;
   }
}

/* Argument sampler portion of rp_stage_key. */
static void
reference_samplers(const struct mfrp_stage_bindings *b, struct sampler_key *smp_key)
{
   for (unsigned s = 0; s < MFCS_MAX_SAMPLERS; s++) {
      const struct mfcs_sampler *bs = &b->samplers[s];
      struct sampler_key *k = &smp_key[s];
      k->used = 1;
      k->normalized = 1;
      if (!bs->valid)
         continue;   /* undefined in Metal: nearest, clamp to edge, normalised */
      k->normalized = 1;
      k->min_linear = bs->min_linear;
      k->mag_linear = bs->mag_linear;
      k->addr_s = bs->addr_s;
      k->addr_t = bs->addr_t;
      k->normalized = bs->normalized;
      k->border = bs->border;
      k->mip = bs->mip;
      k->addr_r = bs->addr_r;
      k->compare = bs->compare;
      smp_key_from(k, bs);
   }
}

/* Key preparation in mfcs_dispatch at 8962612, returning the first error
 * and the partially filled key before any compilation or submission. */
static struct pectin_cs_key_status
reference_compute_key(const struct pectin_cs_usage *usage, const uint32_t groups[3], const uint32_t local[3],
                      const uint32_t *grid, const uint8_t dimensions[16], const struct mfcs_bindings *bind,
                      unsigned count, const uint64_t bits[8], struct rp_key *key)
{
   struct pectin_cs_key_status result = {0};
   const uint32_t used = usage->tex_read_mask | usage->tex_write_mask | usage->tex_query_mask;
   for (unsigned t = 0; t < MFCS_MAX_TEXTURES; t++) {
      if (!(used & (1u << t)))
         continue;
      const struct mfcs_texture *bt = &bind->textures[t];
      if (!bt->handle) {
         result.status = PECTIN_BIND_UNBOUND_TEXTURE;
         result.slot = t;
         return result;
      }
      const struct pectin_metal_texture_key binding = pectin_metal_texture_key(
         bt, dimensions[t], false, usage->tex_read_mask & (1u << t), usage->tex_write_mask & (1u << t));
      if (binding.status != PECTIN_BIND_READY) {
         result.status = binding.status;
         result.slot = t;
         result.expected = binding.expected;
         result.level = binding.level;
         return result;
      }
      const struct fmt_desc *f = pectin_texture_slot(binding.format);
      if (f && f->id == F_RGBA16F && ((usage->tex_read_mask & ~usage->tex_write_mask) & (1u << t)) &&
          prefer_raster_reads(bt, groups, local, grid))
         result.raster_reads |= 1u << t;
      key->fs_tex[t] = binding.format;
      key->fs_swz[t] = binding.swizzle;
   }
   for (unsigned s = 0; s < MFCS_MAX_SAMPLERS; s++) {
      if (!(usage->smp_mask & (1u << s)))
         continue;
      if (!bind->samplers[s].valid) {
         result.status = PECTIN_BIND_UNBOUND_SAMPLER;
         result.slot = s;
         return result;
      }
      key->fs_smp[s] = pectin_sampler_key(bind->samplers[s]);
   }
   for (unsigned i = 0; i < count && i < 8; i++)
      decode_inline_sampler(bits[i], &key->fs_smp[MFCS_MAX_SAMPLERS + i]);
   return result;
}
