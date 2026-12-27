/* Private Metal texture and sampler ABI shared with graphics-compiler. */
#ifndef PECTIN_MFCS_TEXTURE_H
#define PECTIN_MFCS_TEXTURE_H

#include "mfcs.h"
#include <stdbool.h>

enum fmt_id {
   F_NONE = 0, F_RGBA8, F_BGRA8, F_R8, F_A8, F_RG8, F_RGBA16F, F_RG16F, F_R16F, F_RGBA32F,
   F_RG32F, F_R32F, F_RGBA16UN, F_RG16UN, F_R16UN, F_RGB10A2,
   F_GBGR422,   /* MTLPixelFormatGBGR422 (240): bytes Y'0 Cb Y'1 Cr ('yuvs'); read-only */
   F_BGRG422,   /* MTLPixelFormatBGRG422 (241): bytes Cb Y'0 Cr Y'1 ('2vuy'); read-only */
   F_X420,      /* MTLPixelFormatRGB10_420_2P (543): the raw values of an 'x420' picture, whose Cb Cr plane is bound
                 * as level 1; read-only */
   F_R32UI,     /* MTLPixelFormatR32Uint (53): written (VideoToolbox packs 4 Y' or 2 CbCr per texel) */
   F_D32F,      /* MTLPixelFormatDepth32Float (252): read and sampled as (d, d, d, 1) */
   F_D16,       /* MTLPixelFormatDepth16Unorm (250) */
   F_RG16UI,    /* RG16Uint jump-flood coordinates */
   F_RGB10A2UI,
   F_S8,        /* stencil in V3D's UIF layout; the pitch parameter holds uif_param */
   F_INT,       /* every other integer format: fmt_desc.nc channels of .bits bits, .sgn signed */
   F_ASTC,      /* 16 bytes per block, TMU only */
   F_ETC,       /* ETC2 and EAC, 'bpp' bytes per block of 4 x 4, TMU only. fmt_desc.nc: from MF_FORMAT_ETC2_RGB8 */
   F_RG11B10F,
   F_RGB9E5,
   F_SNORM,     /* fmt_desc.nc channels of .bits bits */
   F_PACKED16,  /* B5G6R5, A1BGR5, ABGR4 and BGR5A1 */
   F_BC,        /* BC1 to BC5 (fmt_desc.nc): bpp bytes per block of 4 x 4 */
   F_COUNT
};

/* Static catalog entry. The one-based key is part of shader variant keys.
 * tmu is an mf_format or UINT8_MAX for memory reads. The packed pairs
 * are the first bit and width of the RGBA channels in F_PACKED16. */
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

/* Descriptors are immutable and valid for the lifetime of the loaded image. */
const struct fmt_desc *pectin_texture_format(uint32_t metal);
uint32_t pectin_texture_block_height(uint32_t metal, uint32_t (*astc_height)(uint32_t format));
const struct fmt_desc *pectin_texture_slot(uint8_t key);
uint8_t pectin_texture_target(uint32_t metal); /* mf_format or UINT8_MAX */
uint32_t pectin_texture_swizzle(uint32_t swizzle); /* zero for identity, UINT32_MAX for invalid */

struct sampler_key pectin_sampler_key(struct mfcs_sampler sampler);
struct sampler_key pectin_sampler_inline(uint64_t bits, float lo, float hi);
struct pectin_sampler_state pectin_sampler_state(struct sampler_key key, bool present,
                                                  uint32_t channels, uint32_t swizzle);

/* Build the predicted fragment textures in zeroed scratch storage. */
bool pectin_render_predictable(uint32_t vs_tex, uint32_t vs_smp, uint32_t fs_tex, uint32_t fs_smp,
                               uint32_t tmu_tex, uint32_t tmu_smp);
void pectin_render_predict_bindings(uint32_t mask, struct mfcs_texture textures[MFCS_MAX_TEXTURES]);

struct pectin_stage_status {
   uint8_t status, slot, expected; /* first PECTIN_BIND_* error and its texture slot */
   bool fragment;
};
_Static_assert(sizeof(struct pectin_stage_status) == 4 && _Alignof(struct pectin_stage_status) == 1 &&
               offsetof(struct pectin_stage_status, status) == 0 && offsetof(struct pectin_stage_status, slot) == 1 &&
               offsetof(struct pectin_stage_status, expected) == 2 && offsetof(struct pectin_stage_status, fragment) == 3,
               "pectin_stage_status");

struct pectin_key_state {
   uint32_t raster_mask, tmu_textures, tmu_samplers;
   uint8_t layer_prim, points;
   bool prediction;
};
struct pectin_key_stage {
   uint32_t tex_mask, smp_mask, inline_count;
   const uint8_t *dimensions;
   const uint64_t *inline_bits;
   const struct mfcs_texture *textures;
   const struct mfcs_sampler *samplers;
};
_Static_assert(sizeof(struct pectin_key_state) == 16 && _Alignof(struct pectin_key_state) == 4 &&
               offsetof(struct pectin_key_state, raster_mask) == 0 && offsetof(struct pectin_key_state, tmu_textures) == 4 &&
               offsetof(struct pectin_key_state, tmu_samplers) == 8 && offsetof(struct pectin_key_state, layer_prim) == 12 &&
               offsetof(struct pectin_key_state, points) == 13 && offsetof(struct pectin_key_state, prediction) == 14,
               "render variant state");
_Static_assert(sizeof(struct pectin_key_stage) == 48 && _Alignof(struct pectin_key_stage) == 8 &&
               offsetof(struct pectin_key_stage, tex_mask) == 0 && offsetof(struct pectin_key_stage, smp_mask) == 4 &&
               offsetof(struct pectin_key_stage, inline_count) == 8 && offsetof(struct pectin_key_stage, dimensions) == 16 &&
               offsetof(struct pectin_key_stage, inline_bits) == 24 && offsetof(struct pectin_key_stage, textures) == 32 &&
               offsetof(struct pectin_key_stage, samplers) == 40, "render variant stage");

/* Lend vertex and fragment arrays for this call. Initialize selected handles and valid flags,
 * complete bound descriptors and their dimensions, and the first min(inline_count, 8) words.
 * The decoder retains no pointers. The exclusive key and optional sampler outputs are disjoint. */
struct rp_key;
struct pectin_stage_status pectin_render_key(
   struct rp_key *key, struct pectin_key_state state, const struct pectin_key_stage stages[2],
   const uint32_t texture_samplers[MFCS_MAX_TEXTURES], struct sampler_key *original,
   void (*decode)(uint64_t, struct sampler_key *));
/* Only the first min(size, MFRP_MAX_CONFIG) bytes must be initialized. */
void pectin_render_config_key(struct rp_key *key, uint8_t size, const uint8_t config[MFRP_MAX_CONFIG], uint8_t stencil);

struct pectin_cs_usage;
struct pectin_cs_key_status {
   uint8_t status, slot, expected, level;
   uint32_t raster_reads;
};
_Static_assert(sizeof(struct pectin_cs_key_status) == 8 && _Alignof(struct pectin_cs_key_status) == 4 &&
               offsetof(struct pectin_cs_key_status, status) == 0 && offsetof(struct pectin_cs_key_status, slot) == 1 &&
               offsetof(struct pectin_cs_key_status, expected) == 2 && offsetof(struct pectin_cs_key_status, level) == 3 &&
               offsetof(struct pectin_cs_key_status, raster_reads) == 4, "pectin_cs_key_status");

/* Same binding inputs as pectin_render_key. Supply separate zeroed key arrays
 * and the original dispatch dimensions. A null grid selects groups times local. */
struct pectin_cs_key_status pectin_cs_stage_key(
   const struct pectin_cs_usage *usage, const uint32_t groups[3], const uint32_t local[3], const uint32_t *grid,
   uint32_t inline_count, const uint8_t dimensions[MFCS_MAX_TEXTURES], const uint64_t inline_bits[8],
   const struct mfcs_texture textures[MFCS_MAX_TEXTURES], const struct mfcs_sampler samplers[MFCS_MAX_SAMPLERS],
   uint8_t formats[MFCS_MAX_TEXTURES], uint32_t swizzles[MFCS_MAX_TEXTURES],
   struct sampler_key keys[MFCS_MAX_SAMPLERS + 8], void (*decode)(uint64_t, struct sampler_key *));

/* The 16 argument samplers are followed by inline samplers, which keep their full keys. */
void pectin_texture_canonicalize(uint8_t textures[MFCS_MAX_TEXTURES], uint32_t swizzles[MFCS_MAX_TEXTURES],
                                  struct sampler_key samplers[MFCS_MAX_SAMPLERS], uint32_t texture_mask,
                                  uint32_t sampler_mask, const uint32_t texture_samplers[MFCS_MAX_TEXTURES],
                                  uint32_t raster_mask);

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
