#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Texels per stored element: the block of a compressed texture, else 1 x 1.
typedef struct {
    uint8_t width, height;
} PectinBlock;

// A native caller can inspect the storage format without borrowing the texture.
typedef struct {
    PectinBlock block;
    uint8_t bytes;
    bool pvrtc;
    uint8_t decoded, texel;
    bool readable;
} PectinPixelFormat;

_Static_assert(sizeof(PectinPixelFormat) == 7 && _Alignof(PectinPixelFormat) == 1 &&
               offsetof(PectinPixelFormat, block) == 0 && offsetof(PectinPixelFormat, bytes) == 2 &&
               offsetof(PectinPixelFormat, pvrtc) == 3 && offsetof(PectinPixelFormat, decoded) == 4 &&
               offsetof(PectinPixelFormat, texel) == 5 && offsetof(PectinPixelFormat, readable) == 6,
               "Metal pixel format");
PectinPixelFormat pectin_metal_pixel_format(size_t format);
size_t pectin_metal_block_count(size_t extent, size_t side);
bool pectin_metal_same_block(size_t a, size_t b);
uint32_t pectin_metal_bilerp(uint32_t a, uint32_t b, uint32_t c, uint32_t d, uint32_t x, uint32_t y);
// Supply a complete readable or writable texel at x. Optional XR coverage
// is one initialized byte per pixel and may be absent.
uint32_t pectin_metal_read_pixel(const uint8_t *row, const uint8_t *alpha, size_t x, size_t format);
void pectin_metal_write_pixel(uint8_t *row, size_t x, size_t format, uint32_t color);

static inline PectinBlock pectin_block(size_t format) { return pectin_metal_pixel_format(format).block; }
static inline size_t pectin_blocks(size_t extent, size_t side) { return pectin_metal_block_count(extent, side); }
static inline bool pectin_pvrtc(size_t format) { return pectin_metal_pixel_format(format).pvrtc; }
static inline bool pectin_compressed(size_t format) { return pectin_block(format).width > 1; }
static inline bool pectin_same_block(size_t a, size_t b) { return pectin_metal_same_block(a, b); }
static inline size_t pectin_decoded_format(size_t format) { return pectin_metal_pixel_format(format).decoded; }
static inline size_t pectin_texel_format(size_t format) { return pectin_metal_pixel_format(format).texel; }
static inline size_t pectin_bpp(size_t format) { return pectin_metal_pixel_format(format).bytes; }
static inline bool pectin_can_read(size_t format) { return pectin_metal_pixel_format(format).readable; }
