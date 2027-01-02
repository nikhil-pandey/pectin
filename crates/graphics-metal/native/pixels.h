#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Texels per stored element: the block of a compressed texture, else 1 x 1.
typedef struct {
    uint8_t width, height;
} PectinBlock;

PectinBlock pectin_block(size_t format);
size_t pectin_blocks(size_t extent, size_t side);
bool pectin_pvrtc(size_t format);
bool pectin_compressed(size_t format);
bool pectin_same_block(size_t a, size_t b);
size_t pectin_decoded_format(size_t format);
size_t pectin_texel_format(size_t format);
size_t pectin_bpp(size_t format);
bool pectin_can_read(size_t format);
uint32_t pectin_metal_bilerp(uint32_t a, uint32_t b, uint32_t c, uint32_t d, uint32_t x, uint32_t y);
// Supply a complete readable or writable texel at x. Optional XR coverage
// is one initialized byte per pixel and may be absent.
uint32_t pectin_metal_read_pixel(const uint8_t *row, const uint8_t *alpha, size_t x, size_t format);
void pectin_metal_write_pixel(uint8_t *row, size_t x, size_t format, uint32_t color);
