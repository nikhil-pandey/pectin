#pragma once

// Included by renderer/texture.h after the fixed texture and Mesa declarations.
// The indirect mapping, Mesa packers and IOKit connection stay native.
typedef struct {
    PectinFixedAllocation record;
    uint32_t used, filter;
    float max_lod;
    uint8_t wrap;
    bool nearest, mip_nearest, anisotropy;
} PectinFixedSampler;

_Static_assert(sizeof(PectinTexture) == 20 && _Alignof(PectinTexture) == 4 &&
               offsetof(PectinTexture, width) == 0 && offsetof(PectinTexture, height) == 4 &&
               offsetof(PectinTexture, last_level) == 8 && offsetof(PectinTexture, rows) == 12 &&
               offsetof(PectinTexture, xor_rows) == 16, "Fixed RGBA8 texture");
_Static_assert(sizeof(PectinSurface) == 8 && _Alignof(PectinSurface) == 4 &&
               offsetof(PectinSurface, base) == 0 && offsetof(PectinSurface, bytes) == 4,
               "Fixed RGBA8 surface");
_Static_assert(sizeof(PectinFixedSampler) == 28 && _Alignof(PectinFixedSampler) == 4 &&
               offsetof(PectinFixedSampler, record) == 0 && offsetof(PectinFixedSampler, used) == 12 &&
               offsetof(PectinFixedSampler, filter) == 16 && offsetof(PectinFixedSampler, max_lod) == 20 &&
               offsetof(PectinFixedSampler, wrap) == 24 && offsetof(PectinFixedSampler, nearest) == 25 &&
               offsetof(PectinFixedSampler, mip_nearest) == 26 && offsetof(PectinFixedSampler, anisotropy) == 27,
               "Fixed sampler parameters");
_Static_assert(V3D71_TFU_ICFG_FORMAT_RASTER == 0 && V3D71_TFU_ICFG_IFORMAT_SHIFT == 23 &&
               TEXTURE_DATA_FORMAT_RGBA8 == 4 && V3D71_TFU_ICFG_OTYPE_SHIFT == 16 &&
               V3D71_TFU_IOC_FORMAT_UIF_NO_XOR == 6 && V3D71_TFU_IOC_FORMAT_UIF_XOR == 7 &&
               V3D71_TFU_IOC_STRIDE_SHIFT == 16 && V3D71_TFU_IOC_FORMAT_SHIFT == 12 &&
               V3D71_TFU_IOC_NUMMM_SHIFT == 4, "Fixed TFU fields");
_Static_assert(V3D_WRAP_MODE_REPEAT == 0 && V3D_WRAP_MODE_CLAMP == 1 &&
               V3D71_TEXTURE_SHADER_STATE_length <= 32 && V3D71_SAMPLER_STATE_length <= 32,
               "Fixed sampler records");

PectinTexture pectin_metal_fixed_texture(uint32_t width, uint32_t height, uint32_t level);
uint32_t pectin_metal_fixed_mip_count(uint32_t width, uint32_t height);
PectinSurface pectin_metal_fixed_surface(PectinTexture);
PectinTfuJob pectin_metal_fixed_transfer(PectinTexture, uint32_t source, uint32_t destination, uint32_t pitch);
PectinFixedSampler pectin_metal_fixed_sampler(PectinFixedStream, PectinTexture, bool linear, bool clamp);

static inline PectinTexture pectin_texture(uint32_t width, uint32_t height, uint32_t level) {
    return pectin_metal_fixed_texture(width, height, level);
}

static inline uint32_t pectin_mip_count(uint32_t width, uint32_t height) {
    return pectin_metal_fixed_mip_count(width, height);
}

static inline PectinSurface pectin_surface(PectinTexture t) {
    return pectin_metal_fixed_surface(t);
}

static inline PectinTfuJob pectin_transfer(PectinTexture t, uint32_t source,
                                          uint32_t destination, uint32_t pitch) {
    return pectin_metal_fixed_transfer(t, source, destination, pitch);
}

static inline bool pectin_sampler(PectinRenderer *ctx, PectinTexture t, uint32_t source,
                                   bool bgra, bool linear, bool clamp, uint32_t *image, uint32_t *filter) {
    if (!ctx || !source || !t.width || !t.height) return false;
    const PectinFixedSampler plan = pectin_metal_fixed_sampler(pectin_fixed_stream(ctx), t, linear, clamp);
    // Retain alignment padding even when the two records do not fit.
    ctx->pass.indirect_bytes = plan.used;
    if (!plan.record.valid || !ctx->indirect.cpu) return false;
    uint8_t *pair = ctx->indirect.cpu + plan.record.start;

    const struct V3D71_TEXTURE_SHADER_STATE texture = {
        .texture_type = TEXTURE_DATA_FORMAT_RGBA8, .texture_base_pointer = source,
        .image_width = t.width, .image_height = t.height, .image_depth = 1,
        .extended = true, .max_level = t.last_level,
        .level_0_is_strictly_uif = true, .level_0_xor_enable = t.xor_rows,
        .r_b_swap = bgra, .swizzle_a = SWIZZLE_ALPHA,
        .swizzle_r = SWIZZLE_RED, .swizzle_g = SWIZZLE_GREEN, .swizzle_b = SWIZZLE_BLUE,
    };
    const struct V3D71_SAMPLER_STATE sampler = {
        .wrap_r = V3D_WRAP_MODE_CLAMP, .wrap_s = plan.wrap, .wrap_t = plan.wrap,
        .mag_filter_nearest = plan.nearest, .min_filter_nearest = plan.nearest,
        .mip_filter_nearest = plan.mip_nearest, .max_level_of_detail = plan.max_lod,
        .anisotropy_enable = plan.anisotropy, .maximum_anisotropy = 3,
    };
    V3D71_TEXTURE_SHADER_STATE_pack(NULL, pair, &texture);
    V3D71_SAMPLER_STATE_pack(NULL, pair + 32, &sampler);
    *image = plan.record.address;
    *filter = plan.filter;
    return true;
}
