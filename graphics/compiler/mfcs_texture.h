/* Private Metal texture and sampler ABI shared with graphics-compiler. */
#ifndef PECTIN_MFCS_TEXTURE_H
#define PECTIN_MFCS_TEXTURE_H

#include "mfcs.h"
#include <stdbool.h>

/* Static catalog entry. The one-based key is part of shader variant keys.
 * tmu is an mf_format or UINT8_MAX for memory reads. The packed pairs
 * are the first bit and width of each RGBA channel in 16-bit packed formats. */
struct fmt_desc {
   uint32_t mtl;
   uint8_t id, bpp, srgb, has_alpha;
   uint8_t nc, bits, sgn, key;
   uint8_t tmu, wide, alignment, integer, subsampled, tmu_only, inexact;
   uint8_t swizzle[4], packed[4][2];
};

struct sampler_key {
   uint8_t used, min_linear, mag_linear, addr_s, addr_t, normalized, border, mip;
   uint8_t addr_r, compare;   /* r address mode (3D); MTLCompareFunction (sample_compare) */
   uint8_t aniso;             /* maxAnisotropy (0, 1: none) */
   uint8_t pad_;
   /* LOD clamps in u4.8 (V3D's SAMPLER_STATE precision): lod_min, and lod_max as 0xfff minus it
    * so that a zeroed key is Metal's default 0 .. no limit; lod_min <= max */
   uint16_t lod_min, lod_max_c;
};

struct pectin_sampler_state {
   uint16_t min_lod, max_lod;
   uint8_t min_linear, mag_linear, wrap_s, wrap_t, border, mip_filter, max_aniso, swizzle[4];
};

/* The variant comparison borrows an immutable catalog entry. */
const struct fmt_desc *pectin_texture_slot(uint8_t key);

struct pectin_key_stage {
   uint32_t tex_mask, smp_mask, inline_count;
   const uint8_t *dimensions;
   const uint64_t *inline_bits;
   const struct mfcs_texture *textures;
   const struct mfcs_sampler *samplers;
};
_Static_assert(sizeof(struct pectin_key_stage) == 48 && _Alignof(struct pectin_key_stage) == 8 &&
               offsetof(struct pectin_key_stage, tex_mask) == 0 && offsetof(struct pectin_key_stage, smp_mask) == 4 &&
               offsetof(struct pectin_key_stage, inline_count) == 8 && offsetof(struct pectin_key_stage, dimensions) == 16 &&
               offsetof(struct pectin_key_stage, inline_bits) == 24 && offsetof(struct pectin_key_stage, textures) == 32 &&
               offsetof(struct pectin_key_stage, samplers) == 40, "render variant stage");

_Static_assert(MFCS_MAX_TEXTURES == 16 && MFCS_MAX_SAMPLERS == 16, "fragment binding slots");
_Static_assert(sizeof(struct fmt_desc) == 32 && _Alignof(struct fmt_desc) == 4 &&
               offsetof(struct fmt_desc, mtl) == 0 && offsetof(struct fmt_desc, id) == 4 &&
               offsetof(struct fmt_desc, bpp) == 5 && offsetof(struct fmt_desc, srgb) == 6 &&
               offsetof(struct fmt_desc, has_alpha) == 7 && offsetof(struct fmt_desc, nc) == 8 &&
               offsetof(struct fmt_desc, bits) == 9 && offsetof(struct fmt_desc, sgn) == 10 &&
               offsetof(struct fmt_desc, key) == 11 && offsetof(struct fmt_desc, tmu) == 12 &&
               offsetof(struct fmt_desc, wide) == 13 && offsetof(struct fmt_desc, alignment) == 14 &&
               offsetof(struct fmt_desc, integer) == 15 && offsetof(struct fmt_desc, subsampled) == 16 &&
               offsetof(struct fmt_desc, tmu_only) == 17 && offsetof(struct fmt_desc, inexact) == 18 &&
               offsetof(struct fmt_desc, swizzle) == 19 && offsetof(struct fmt_desc, packed) == 23,
               "fmt_desc");
_Static_assert(sizeof(struct mfcs_sampler) == 20 && _Alignof(struct mfcs_sampler) == 4 &&
               offsetof(struct mfcs_sampler, valid) == 0 && offsetof(struct mfcs_sampler, min_linear) == 1 &&
               offsetof(struct mfcs_sampler, mag_linear) == 2 && offsetof(struct mfcs_sampler, addr_s) == 3 &&
               offsetof(struct mfcs_sampler, addr_t) == 4 && offsetof(struct mfcs_sampler, normalized) == 5 &&
               offsetof(struct mfcs_sampler, border) == 6 && offsetof(struct mfcs_sampler, mip) == 7 &&
               offsetof(struct mfcs_sampler, addr_r) == 8 && offsetof(struct mfcs_sampler, compare) == 9 &&
               offsetof(struct mfcs_sampler, lod_clamp) == 10 && offsetof(struct mfcs_sampler, max_aniso) == 11 &&
               offsetof(struct mfcs_sampler, lod_min) == 12 && offsetof(struct mfcs_sampler, lod_max) == 16,
               "mfcs_sampler");
_Static_assert(sizeof(struct sampler_key) == 16 && _Alignof(struct sampler_key) == 2 &&
               offsetof(struct sampler_key, used) == 0 && offsetof(struct sampler_key, min_linear) == 1 &&
               offsetof(struct sampler_key, mag_linear) == 2 && offsetof(struct sampler_key, addr_s) == 3 &&
               offsetof(struct sampler_key, addr_t) == 4 && offsetof(struct sampler_key, normalized) == 5 &&
               offsetof(struct sampler_key, border) == 6 && offsetof(struct sampler_key, mip) == 7 &&
               offsetof(struct sampler_key, addr_r) == 8 && offsetof(struct sampler_key, compare) == 9 &&
               offsetof(struct sampler_key, aniso) == 10 && offsetof(struct sampler_key, pad_) == 11 &&
               offsetof(struct sampler_key, lod_min) == 12 && offsetof(struct sampler_key, lod_max_c) == 14,
               "sampler_key");
_Static_assert(sizeof(struct pectin_sampler_state) == 16 && _Alignof(struct pectin_sampler_state) == 2 &&
               offsetof(struct pectin_sampler_state, min_lod) == 0 && offsetof(struct pectin_sampler_state, max_lod) == 2 &&
               offsetof(struct pectin_sampler_state, min_linear) == 4 &&
               offsetof(struct pectin_sampler_state, mag_linear) == 5 &&
               offsetof(struct pectin_sampler_state, wrap_s) == 6 && offsetof(struct pectin_sampler_state, wrap_t) == 7 &&
               offsetof(struct pectin_sampler_state, border) == 8 &&
               offsetof(struct pectin_sampler_state, mip_filter) == 9 &&
               offsetof(struct pectin_sampler_state, max_aniso) == 10 &&
               offsetof(struct pectin_sampler_state, swizzle) == 11,
               "pectin_sampler_state");

#endif
