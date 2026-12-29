#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct RvTex;
struct RvVert;

// The retained texture lends both initialized, immutable mip tables.
// Pixel addresses are copied unchanged or offset into the same storage.
typedef struct {
    const uint8_t *base;
    size_t pitch, width, height, levels;
    const size_t (*offsets)[15], (*pitches)[15];
} PectinMipStorage;

typedef struct {
    size_t offset, pitch, width, height;
} PectinMipLevel;

typedef struct {
    uint32_t offset, width, height, pitch, next_offset, next_width, next_height, next_pitch;
    float mix;
    bool valid;
} PectinSurfaceLevels;

typedef struct {
    int32_t normalized, linear;
    uint8_t min_linear, mag_linear, mip;
    bool valid;
    float min_lod, max_lod;
} PectinTextureFilter;

_Static_assert(sizeof(PectinMipStorage) == 56 && _Alignof(PectinMipStorage) == 8 &&
               offsetof(PectinMipStorage, base) == 0 && offsetof(PectinMipStorage, pitch) == 8 &&
               offsetof(PectinMipStorage, width) == 16 && offsetof(PectinMipStorage, height) == 24 &&
               offsetof(PectinMipStorage, levels) == 32 && offsetof(PectinMipStorage, offsets) == 40 &&
               offsetof(PectinMipStorage, pitches) == 48, "Metal mip storage");
_Static_assert(sizeof(PectinMipLevel) == 32 && _Alignof(PectinMipLevel) == 8 &&
               offsetof(PectinMipLevel, offset) == 0 && offsetof(PectinMipLevel, pitch) == 8 &&
               offsetof(PectinMipLevel, width) == 16 && offsetof(PectinMipLevel, height) == 24,
               "Metal mip level");
_Static_assert(sizeof(PectinSurfaceLevels) == 40 && _Alignof(PectinSurfaceLevels) == 4 &&
               offsetof(PectinSurfaceLevels, offset) == 0 && offsetof(PectinSurfaceLevels, width) == 4 &&
               offsetof(PectinSurfaceLevels, height) == 8 && offsetof(PectinSurfaceLevels, pitch) == 12 &&
               offsetof(PectinSurfaceLevels, next_offset) == 16 && offsetof(PectinSurfaceLevels, next_width) == 20 &&
               offsetof(PectinSurfaceLevels, next_height) == 24 && offsetof(PectinSurfaceLevels, next_pitch) == 28 &&
               offsetof(PectinSurfaceLevels, mix) == 32 && offsetof(PectinSurfaceLevels, valid) == 36,
               "WindowServer mip levels");
_Static_assert(sizeof(PectinTextureFilter) == 20 && _Alignof(PectinTextureFilter) == 4 &&
               offsetof(PectinTextureFilter, normalized) == 0 && offsetof(PectinTextureFilter, linear) == 4 &&
               offsetof(PectinTextureFilter, min_linear) == 8 && offsetof(PectinTextureFilter, mag_linear) == 9 &&
               offsetof(PectinTextureFilter, mip) == 10 && offsetof(PectinTextureFilter, valid) == 11 &&
               offsetof(PectinTextureFilter, min_lod) == 12 && offsetof(PectinTextureFilter, max_lod) == 16,
               "Metal texture filter");

// Lend disjoint exclusive output storage. Failed lookup leaves the level
// unchanged. AIR writes the mip count and active prefix only for mip chains.
bool pectin_metal_level(PectinMipStorage, size_t, PectinMipLevel *);
void pectin_metal_bind_mips(PectinMipStorage, uint32_t, uint32_t, uint32_t *, uint32_t (*)[15], uint32_t (*)[15]);
PectinSurfaceLevels pectin_metal_surface_levels(PectinMipStorage, uint32_t, size_t, float);

// Lend an exclusive zeroed record to tex_from, then an initialized record
// to tex_filter. Both draw arrays contain count live slots. A nonzero mask
// byte promises initialized XY and both UV pairs for that vertex. Arrays
// are immutable and disjoint from the record. All borrows end on return.
bool pectin_metal_tex_from(struct RvTex *, PectinMipStorage, size_t, size_t, size_t,
                           const uint8_t *, size_t, size_t, PectinTextureFilter);
void pectin_metal_tex_filter(struct RvTex *, PectinMipStorage, bool, PectinTextureFilter,
                             const struct RvVert *, const uint8_t *, size_t, size_t, bool);
