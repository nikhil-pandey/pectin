#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// pixels.h supplies nonzero texels per block. Only Stencil8 and
// Depth32Float_Stencil8 use a UIF pitch callback from mfcs.h.
typedef struct {
    size_t width, height, bytes;
    uint32_t (*uif_pitch)(uint32_t, uint32_t);
} PectinMetalBlock;

typedef struct {
    size_t pitch, bytes;
} PectinMetalImage;

typedef struct {
    size_t levels, bytes;
    size_t offsets[15], pitches[15];
} PectinMetalMipChain;

// Keep the value types in sync with src/texture_ffi.rs on arm64 and x86_64.
_Static_assert(sizeof(PectinMetalBlock) == 32 && _Alignof(PectinMetalBlock) == 8 &&
               offsetof(PectinMetalBlock, width) == 0 && offsetof(PectinMetalBlock, height) == 8 &&
               offsetof(PectinMetalBlock, bytes) == 16 && offsetof(PectinMetalBlock, uif_pitch) == 24,
               "Metal block layout");
_Static_assert(sizeof(PectinMetalImage) == 16 && _Alignof(PectinMetalImage) == 8 &&
               offsetof(PectinMetalImage, pitch) == 0 && offsetof(PectinMetalImage, bytes) == 8,
               "Metal image layout");
_Static_assert(sizeof(PectinMetalMipChain) == 256 && _Alignof(PectinMetalMipChain) == 8 &&
               offsetof(PectinMetalMipChain, levels) == 0 && offsetof(PectinMetalMipChain, bytes) == 8 &&
               offsetof(PectinMetalMipChain, offsets) == 16 && offsetof(PectinMetalMipChain, pitches) == 136,
               "Metal mip layout");

PectinMetalImage pectin_metal_image(PectinMetalBlock block, size_t width, size_t height, bool multisample);
PectinMetalMipChain pectin_metal_mip_chain(PectinMetalBlock block, PectinMetalImage base, size_t width,
                                           size_t height, size_t depth, size_t images, size_t requested);
bool pectin_metal_prefers_gpu(size_t width, size_t height, size_t format, size_t bytes, size_t images,
                              size_t levels, bool window_server, bool target);
