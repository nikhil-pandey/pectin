#pragma once
#include "../../../graphics/metal/renderer/context.h"
#include "../../../graphics/metal/renderer/packets.h"

#include <broadcom/common/v3d_tfu.h>

// Geometry shared by allocation, texture formatting and sampling of RGBA8.
// A UIF block contains four 4x4 utiles. A column spans four blocks.
typedef struct {
    uint32_t width, height, last_level;
    uint32_t rows;
    bool xor_rows;
} PectinTexture;

typedef struct {
    uint32_t base, bytes;
} PectinSurface;

_Static_assert(sizeof(PectinTexture) == 20 && _Alignof(PectinTexture) == 4 &&
               offsetof(PectinTexture, width) == 0 && offsetof(PectinTexture, height) == 4 &&
               offsetof(PectinTexture, last_level) == 8 && offsetof(PectinTexture, rows) == 12 &&
               offsetof(PectinTexture, xor_rows) == 16, "Fixed RGBA8 texture");
_Static_assert(sizeof(PectinSurface) == 8 && _Alignof(PectinSurface) == 4 &&
               offsetof(PectinSurface, base) == 0 && offsetof(PectinSurface, bytes) == 4,
               "Fixed RGBA8 surface");
_Static_assert(V3D71_TFU_ICFG_FORMAT_RASTER == 0 && V3D71_TFU_ICFG_IFORMAT_SHIFT == 23 &&
               TEXTURE_DATA_FORMAT_RGBA8 == 4 && V3D71_TFU_ICFG_OTYPE_SHIFT == 16 &&
               V3D71_TFU_IOC_FORMAT_UIF_NO_XOR == 6 && V3D71_TFU_IOC_FORMAT_UIF_XOR == 7 &&
               V3D71_TFU_IOC_STRIDE_SHIFT == 16 && V3D71_TFU_IOC_FORMAT_SHIFT == 12 &&
               V3D71_TFU_IOC_NUMMM_SHIFT == 4, "Fixed TFU fields");
_Static_assert(V3D_WRAP_MODE_REPEAT == 0 && V3D_WRAP_MODE_CLAMP == 1 &&
               V3D71_TEXTURE_SHADER_STATE_length <= 32 && V3D71_SAMPLER_STATE_length <= 32,
               "Fixed sampler records");

_Static_assert(SWIZZLE_RED == 2 && SWIZZLE_GREEN == 3 && SWIZZLE_BLUE == 4 && SWIZZLE_ALPHA == 5,
               "Fixed identity swizzle");
_Static_assert(PECTIN_SUBMIT_TFU == 4, "Fixed TFU selector");
_Static_assert(sizeof(PectinTfuJob) == 48 && _Alignof(PectinTfuJob) == 4 &&
               offsetof(PectinTfuJob, icfg) == 0 && offsetof(PectinTfuJob, iia) == 4 &&
               offsetof(PectinTfuJob, iis) == 8 && offsetof(PectinTfuJob, ica) == 12 &&
               offsetof(PectinTfuJob, iua) == 16 && offsetof(PectinTfuJob, ioa) == 20 &&
               offsetof(PectinTfuJob, ios) == 24 && offsetof(PectinTfuJob, ioc) == 28 &&
               offsetof(PectinTfuJob, coef) == 32, "Metal TFU request");

PectinTexture pectin_texture(uint32_t width, uint32_t height, uint32_t level);
uint32_t pectin_mip_count(uint32_t width, uint32_t height);
PectinSurface pectin_surface(PectinTexture);
bool pectin_upload_texture(mach_port_t, PectinTexture, uint32_t source, uint32_t destination, uint32_t pitch);
bool pectin_sampler(PectinRenderer *, PectinTexture, uint32_t source, bool bgra, bool linear, bool clamp,
                    uint32_t *image, uint32_t *filter);

PECTIN_PACKER(TEXTURE_SHADER_STATE, 24, 96);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, pad, 0, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, texture_base_pointer_cr, 4, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, texture_base_pointer_cb, 8, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, chroma_offset_y, 12, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, chroma_offset_x, 16, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, uif_xor_disable, 20, 1);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, level_0_is_strictly_uif, 21, 1);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, level_0_xor_enable, 22, 1);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, level_0_ub_pad, 24, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, base_level, 28, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, max_level, 32, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, swizzle_a, 36, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, swizzle_b, 40, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, swizzle_g, 44, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, swizzle_r, 48, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, extended, 52, 1);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, texture_type, 56, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, image_depth, 60, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, image_height, 64, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, image_width, 68, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, array_stride_64_byte_aligned, 72, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, r_b_swap, 76, 1);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, texture_base_pointer, 80, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, reverse, 84, 1);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, transfer_func, 88, 4);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, flip_texture_y_axis, 92, 1);
PECTIN_MEMBER(TEXTURE_SHADER_STATE, flip_texture_x_axis, 93, 1);
PECTIN_PACKER(SAMPLER_STATE, 24, 64);
PECTIN_MEMBER(SAMPLER_STATE, border_color_word_3, 0, 4);
PECTIN_MEMBER(SAMPLER_STATE, border_color_word_2, 4, 4);
PECTIN_MEMBER(SAMPLER_STATE, border_color_word_1, 8, 4);
PECTIN_MEMBER(SAMPLER_STATE, border_color_word_0, 12, 4);
PECTIN_MEMBER(SAMPLER_STATE, maximum_anisotropy, 16, 4);
PECTIN_MEMBER(SAMPLER_STATE, border_color_mode, 20, 4);
PECTIN_MEMBER(SAMPLER_STATE, wrap_i_border, 24, 1);
PECTIN_MEMBER(SAMPLER_STATE, wrap_r, 28, 4);
PECTIN_MEMBER(SAMPLER_STATE, wrap_t, 32, 4);
PECTIN_MEMBER(SAMPLER_STATE, wrap_s, 36, 4);
PECTIN_MEMBER(SAMPLER_STATE, fixed_bias, 40, 4);
PECTIN_MEMBER(SAMPLER_STATE, max_level_of_detail, 44, 4);
PECTIN_MEMBER(SAMPLER_STATE, min_level_of_detail, 48, 4);
PECTIN_MEMBER(SAMPLER_STATE, srgb_disable, 52, 1);
PECTIN_MEMBER(SAMPLER_STATE, depth_compare_function, 56, 4);
PECTIN_MEMBER(SAMPLER_STATE, anisotropy_enable, 60, 1);
PECTIN_MEMBER(SAMPLER_STATE, mip_filter_nearest, 61, 1);
PECTIN_MEMBER(SAMPLER_STATE, min_filter_nearest, 62, 1);
PECTIN_MEMBER(SAMPLER_STATE, mag_filter_nearest, 63, 1);
