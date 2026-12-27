/* The compiler keys are compared byte for byte, including the eight inline
 * samplers that follow the argument samplers in the fragment variant. */
#include "graphics/compiler/mfcs_texture.h"
#include "graphics/compiler/mfcs_pass.h"
#include "graphics/compiler/mfcs_dispatch.h"
#include "graphics/compiler/texture_access.h"
#include <assert.h>
#include <math.h>
#include <string.h>

struct mfrp_pipeline {
   struct {
      uint32_t tmu_tex_mask, tmu_smp_mask, tmu_tex_smp[MFCS_MAX_TEXTURES];
   } fs;
};

struct rp_key {
   uint32_t raster_fragment_mask;
   uint8_t fs_tex[MFCS_MAX_TEXTURES];
   uint32_t fs_swz[MFCS_MAX_TEXTURES];
   struct sampler_key fs_smp[MFCS_MAX_SAMPLERS + 8];
};

/* Both implementations receive the same decoded floats. Production uses
 * Mesa's half conversion in the adapter. */
static float
_mesa_half_to_float(uint16_t bits)
{
   _Float16 value;
   memcpy(&value, &bits, sizeof(value));
   return value;
}

#include "reference.inc"

static unsigned formats, bindings, samplers, variants;

static void
compare_binding(const struct sampler_key *key, const uint8_t swizzle[4], uint32_t app)
{
   struct mf_texture_binding ref = {0};
   rp_sampler_state(&ref, key);
   memcpy(ref.swizzle, swizzle, 4);
   swz_compose(ref.swizzle, app);
   uint32_t channels;
   memcpy(&channels, swizzle, 4);
   struct pectin_sampler_state state = pectin_sampler_state(key ? *key : (struct sampler_key){0},
                                                            key != NULL, channels, app);
   assert(state.min_linear == ref.min_linear && state.mag_linear == ref.mag_linear);
   assert(state.wrap_s == ref.wrap_s && state.wrap_t == ref.wrap_t && state.border == ref.border);
   assert(state.mip_filter == ref.mip_filter && state.max_aniso == ref.max_aniso);
   assert(state.min_lod == ref.min_lod && state.max_lod == ref.max_lod);
   assert(!memcmp(state.swizzle, ref.swizzle, 4));
   bindings++;
}

static void
compare_format(uint32_t mtl)
{
   bool ok;
   const enum mf_format target = rp_rt_format(mtl, &ok);
   assert(pectin_texture_target(mtl) == (ok ? target : UINT8_MAX));
   const struct fmt_desc *ref = fmt_lookup(mtl), *rust = pectin_texture_format(mtl);
   assert((ref != NULL) == (rust != NULL));
   if (!ref)
      return;
   assert(!memcmp(ref, rust, offsetof(struct fmt_desc, key)));
   assert(rust->key == ref - k_formats + 1 && pectin_texture_slot(rust->key) == rust);
   assert(rust->integer == fmt_is_int(ref) && rust->subsampled == fmt_is_subsampled(ref));
   assert(rust->tmu_only == fmt_is_tmu_only(ref) && rust->inexact == tmu_inexact_format(ref));
   assert(rust->alignment == (ref->bpp > 4 ? 8 : fmt_is_subsampled(ref) ? 4 : ref->bpp));
   if (ref->id == F_PACKED16)
      assert(!memcmp(rust->packed, packed16_bits(ref), sizeof(rust->packed)));
   formats++;

   enum mf_format sampled;
   bool wide;
   uint8_t sw[4];
   if (!tmu_format(ref, &sampled, sw, &wide)) {
      assert(rust->tmu == UINT8_MAX && !rust->wide);
      return;
   }
   assert(rust->tmu == sampled && rust->wide == wide && !memcmp(sw, rust->swizzle, 4));
   // All four-channel combinations, including constants and illegal selectors.
   for (unsigned i = 0; i < 4096; ++i) {
      uint32_t app = 0;
      for (unsigned c = 0; c < 4; c++)
         app |= ((i >> (3 * c)) & 7) << (8 * c);
      uint32_t norm = swz_norm(app);
      assert(pectin_texture_swizzle(app) == norm);
      if (norm != UINT32_MAX)
         compare_binding(NULL, sw, norm);
   }
}

static void
compare_samplers(void)
{
   static const float lod[] = { -INFINITY, -1, -0.0f, 0.5f / 256, 1, 1.5f, 3, 15.996f, 16, INFINITY, NAN };
   for (unsigned lo = 0; lo < sizeof(lod) / sizeof(lod[0]); lo++) {
      for (unsigned hi = 0; hi < sizeof(lod) / sizeof(lod[0]); hi++) {
         for (unsigned a = 0; a < 256; a++) {
            struct mfrp_stage_bindings b = {0};
            for (unsigned i = 0; i < MFCS_MAX_SAMPLERS; i++) {
               b.samplers[i] = (struct mfcs_sampler){
                  .valid = i != 0, .min_linear = i & 1, .mag_linear = (i >> 1) & 1,
                  .addr_s = a % 8, .addr_t = i % 8, .addr_r = a, .normalized = (i >> 2) & 1,
                  .border = a / 8 % 4, .mip = a / 32 % 4, .compare = i % 8, .max_aniso = a,
                  .lod_clamp = i & 1, .lod_min = lod[lo], .lod_max = lod[hi],
               };
            }
            struct sampler_key ref[MFCS_MAX_SAMPLERS] = {0};
            reference_samplers(&b, ref);
            for (unsigned i = 0; i < MFCS_MAX_SAMPLERS; i++) {
               struct sampler_key key = pectin_sampler_key(b.samplers[i]);
               assert(!memcmp(&ref[i], &key, sizeof(key)));
               compare_binding(&key, (uint8_t[]){2, 3, 0, 1}, 0x05020304);
               samplers++;
            }
         }
      }
   }

   for (uint32_t i = 0; i <= UINT16_MAX; i++) {
      uint64_t bits = i | ((uint64_t)(i & 255) << 16) | ((uint64_t)i << 24) |
                      ((uint64_t)(UINT16_MAX - i) << 40) | ((uint64_t)(i & 3) << 56);
      struct sampler_key ref = {0};
      decode_inline_sampler(bits, &ref);
      struct sampler_key rust = pectin_sampler_inline(bits, _mesa_half_to_float(bits >> 24),
                                                      _mesa_half_to_float(bits >> 40));
      assert(!memcmp(&ref, &rust, sizeof(rust)));
      samplers++;
   }
}

static void
compare_variants(void)
{
   for (unsigned i = 0; i < sizeof(k_formats) / sizeof(k_formats[0]); i++) {
      for (unsigned mask = 0; mask < 256; mask++) {
         struct mfrp_pipeline p = {0};
         p.fs.tmu_tex_mask = (mask & 1) ? 0xffff : 0x5555;
         p.fs.tmu_smp_mask = (mask & 2) ? 0xffff : 0xaaaa;
         struct rp_key ref = { .raster_fragment_mask = (mask & 4) ? 0x4444 : 0 };
         for (unsigned t = 0; t < MFCS_MAX_TEXTURES; t++) {
            p.fs.tmu_tex_smp[t] = 1u << t;
            if (mask & 8)
               p.fs.tmu_tex_smp[t] |= 1u << ((t + 1) % 16);
            ref.fs_tex[t] = (mask & 16) && (t & 1) ? 0 : 1 + (i + t) % formats;
            ref.fs_swz[t] = 0x05020304;
         }
         for (unsigned j = 0; j < MFCS_MAX_SAMPLERS + 8; j++) {
            ref.fs_smp[j] = (struct sampler_key){
               .used = 1, .min_linear = (mask >> 5) & 1, .mag_linear = (mask >> 6) & 1,
               .normalized = (mask >> 7) & 1, .addr_s = 4, .addr_t = 2, .addr_r = 3,
               .mip = 2, .border = 2, .compare = 6, .aniso = 8, .lod_min = j, .lod_max_c = 9,
            };
         }
         struct rp_key rust = ref;
         rp_canonical_key(&p, &ref);
         pectin_texture_canonicalize(rust.fs_tex, rust.fs_swz, rust.fs_smp, p.fs.tmu_tex_mask,
                                      p.fs.tmu_smp_mask, p.fs.tmu_tex_smp, rust.raster_fragment_mask);
         assert(!memcmp(&ref, &rust, sizeof(ref)));
         variants++;
      }
   }
}

/* Compute and render binding checks from mfcs.c at 0be377c. */
static void
compare_keys(void)
{
   const uint8_t expected[] = {0, 1, 2, 5, 3, 4, 7, 0, 3, 5, 6, 6, 7, 0};
   unsigned cases = 0;
   for (unsigned i = 0; i <= formats; ++i) {
      const struct fmt_desc *f = i < formats ? &k_formats[i] : NULL;
      const unsigned align = !f ? 1 : f->bpp > 4 ? 8 : fmt_is_subsampled(f) ? 4 : f->bpp;
      for (unsigned d = 0; d < sizeof(expected); ++d) {
         for (unsigned mode = 0; mode < 5; ++mode) {
            const bool render = mode == 4, read = mode & 1, write = mode & 2;
            const unsigned want = expected[d];
            for (unsigned variant = 0; variant < 18; ++variant) {
               struct mfcs_texture t = {
                  .handle = 1, .height = variant == 1 ? 1 : 3, .kind = want,
                  .offset = 64, .pitch = 128, .levels = 2, .level_offset = {0, 96}, .level_pitch = {0, 32},
                  .pixel_format = f ? f->mtl : UINT32_MAX, .swizzle = MFCS_SWIZZLE_IDENTITY,
               };
               if (variant == 1 || variant == 2) t.kind = want == 2 ? 3 : 0;
               if (variant == 3) t.kind = 255;
               if (variant == 4) t.offset++;
               if (variant == 5) t.pitch++;
               if (variant == 6) t.level_offset[1] = 32;
               if (variant == 7) t.level_pitch[1]++;
               if (variant == 8) t.level_offset[1]++;
               if (variant == 9) t.levels = UINT32_MAX;
               if (variant == 10) t.swizzle = 0x03040502;
               if (variant == 11) t.swizzle = UINT32_MAX;
               if (variant == 12) t.kind = 7;
               if (variant == 13) t.pitch = t.offset = 1;
               if (variant == 14) t.levels = 0;
               if (variant == 15) t.levels = 1;
               if (variant >= 16) {
                  t.levels = UINT32_MAX;
                  for (unsigned level = 1; level < MFCS_MAX_LEVELS; ++level)
                     t.level_offset[level] = 96;
                  if (variant == 17)
                     t.level_offset[MFCS_MAX_LEVELS - 1] = 32;
               }
               const uint8_t dim = d == 13 ? 255 : d;
               struct pectin_metal_texture_key k = pectin_metal_texture_key(&t, dim, render, read, write);
               const bool access = render || read || write;
               const bool one_row = t.height == 1 && ((want == 1 && !t.kind) || (want == 2 && t.kind == 3));
               const uint32_t swizzle = access ? swz_norm(t.swizzle) : 0;
               if (!f && access) assert(k.status == PECTIN_BIND_UNSUPPORTED);
               else if (write && fmt_is_tmu_only(f)) assert(k.status == PECTIN_BIND_COMPRESSED);
               else if (write && fmt_is_subsampled(f)) assert(k.status == PECTIN_BIND_SUBSAMPLED);
               else if (f && (t.offset % align || t.pitch % align)) assert(k.status == PECTIN_BIND_ALIGNMENT);
               else if (f && !render && t.levels > 1 &&
                        (t.level_offset[1] < t.offset || t.level_pitch[1] % align || t.level_offset[1] % align))
                  assert(k.status == PECTIN_BIND_MIP && k.level == 1);
               else if (f && !render && variant == 9) assert(k.status == PECTIN_BIND_MIP && k.level == 2);
               else if (f && !render && variant == 17)
                  assert(k.status == PECTIN_BIND_MIP && k.level == MFCS_MAX_LEVELS - 1);
               else if (!one_row && t.kind != want) assert(k.status == PECTIN_BIND_KIND && k.expected == want);
               else if (swizzle == UINT32_MAX) assert(k.status == PECTIN_BIND_SWIZZLE);
               else assert(!k.status && k.swizzle == swizzle && k.format == (f ? i + 1 : 0));
               cases++;
            }
         }
      }
   }
   printf("PASS %u texture keys and binding diagnostics\n", cases);
}

static void
compare_compute_keys(void)
{
   const uint32_t groups[3] = {64, 64, 1}, local[3] = {8, 8, 1}, grid[3] = {256, 256, 1};
   const uint32_t formats[] = {115, 70, 194, 240, UINT32_MAX};
   unsigned rejected = 0;
   for (uint32_t mask = 0; mask <= UINT16_MAX; ++mask) {
      struct mfcs_bindings bind;
      uint8_t dimensions[16];
      uint64_t bits[8];
      const unsigned count = mask % 11;
      const uint32_t *threads = mask & 1 ? grid : NULL;
      struct pectin_cs_usage usage = {
         .tex_read_mask = mask, .tex_write_mask = (mask >> 2) & 0x5555,
         .tex_query_mask = (mask << 2) & 0xaaaa, .smp_mask = (mask * 17) & 0xffff,
      };
      for (unsigned i = 0; i < count && i < 8; ++i)
         bits[i] = ((uint64_t)mask << 40) | (i << 16) | mask;
      for (unsigned i = 0; i < 16; ++i) {
         /* Vary a single slot. Leave unselected descriptors and the rest of
          * each missing binding unwritten. */
         unsigned variant = i == (mask >> 8) % 16 ? (mask >> 4) % 16 : 0;
         if ((usage.tex_read_mask | usage.tex_write_mask | usage.tex_query_mask) & (1u << i)) {
            struct mfcs_texture *t = &bind.textures[i];
            if (variant == 5) {
               t->handle = 0;
            } else {
               dimensions[i] = variant == 6 ? 5 : 0;
               *t = (struct mfcs_texture){
                  .handle = i + 1, .width = 1024, .height = 1024, .pitch = variant == 7 ? 8193 : 8192,
                  .pixel_format = formats[variant < 5 ? variant : 0], .swizzle = variant == 8 ? UINT32_MAX : 0x03040502,
                  .levels = variant == 9 ? 2 : 1, .level_pitch = {0, 3},
               };
            }
         }
         if (usage.smp_mask & (1u << i)) {
            if (variant == 10)
               bind.samplers[i].valid = 0;
            else
               bind.samplers[i] = (struct mfcs_sampler){.valid = 1, .addr_s = i % 5, .max_aniso = i, .mip = mask % 3};
         }
      }
      struct rp_key ref = {0}, rust = {0};
      struct pectin_cs_key_status expected = reference_compute_key(
         &usage, groups, local, threads, dimensions, &bind, count, bits, &ref);
      struct pectin_cs_key_status actual = pectin_cs_stage_key(
         &usage, groups, local, threads, count, dimensions, bits, bind.textures, bind.samplers,
         rust.fs_tex, rust.fs_swz, rust.fs_smp, decode_inline_sampler);
      assert(!memcmp(&expected, &actual, sizeof(expected)));
      assert(!memcmp(&ref, &rust, sizeof(ref)));
      rejected += actual.status != PECTIN_BIND_READY;
   }
   printf("PASS 65536 compute stage keys, including %u rejections\n", rejected);
}

int
main(void)
{
   for (uint32_t mtl = 0; mtl <= 1024; mtl++)
      compare_format(mtl);
   compare_format(UINT32_MAX);
   assert(formats == sizeof(k_formats) / sizeof(k_formats[0]));
   assert(!pectin_texture_slot(0) && !pectin_texture_slot(formats + 1) && !pectin_texture_slot(UINT8_MAX));
   compare_keys();
   compare_compute_keys();
   compare_samplers();
   compare_variants();
   printf("PASS %u formats, %u sampler keys, %u hardware bindings, %u fragment variants\n",
          formats, samplers, bindings, variants);
   return 0;
}
