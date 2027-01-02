#pragma once

#include "pixels.h"

typedef struct {
    size_t x, y, z, width, height, depth;
} PectinBox;

typedef struct {
    size_t row, plane;
} PectinStrides;

typedef struct {
    PectinStrides texture, host;
    size_t offset, bytes, rows, planes;
} PectinTransfer;

typedef struct {
    size_t width, height, images, levels;
    bool volume;
} PectinMetalTexture;

typedef enum {
    PectinBlitOK, PectinBlitSlice, PectinBlitDepth, PectinBlitTwoPlane, PectinBlitLevel,
    PectinBlitBlocks, PectinBlitBounds,
} PectinBlitError;

typedef struct {
    size_t source_level, destination_level, levels, slices;
} PectinMetalRun;

typedef enum {
    PectinRunOK, PectinRunLevels, PectinRunSlices, PectinRunVolume,
} PectinRunError;

typedef enum {
    PectinBufferOK, PectinBufferRow, PectinBufferPlane, PectinBufferBounds,
} PectinBufferError;

typedef struct {
    size_t pitch;
    PectinBufferError error;
} PectinMetalBufferPlan;

typedef struct {
    PectinStrides strides;
    size_t offset, length;
} PectinMetalBufferRegion;

typedef struct {
    size_t width, height, images, first_image, columns, rows, row_bytes;
    PectinBlitError error;
    bool base_image, tfu;
    PectinMetalBufferPlan buffer;
} PectinMetalBlit;

_Static_assert(sizeof(PectinBlitError) == 4 && sizeof(PectinRunError) == 4 && sizeof(PectinBufferError) == 4,
               "Metal blit errors");
_Static_assert(sizeof(PectinBlock) == 2 && _Alignof(PectinBlock) == 1 &&
               offsetof(PectinBlock, width) == 0 && offsetof(PectinBlock, height) == 1,
               "Metal BlockSize layout");
_Static_assert(sizeof(PectinBox) == 48 && _Alignof(PectinBox) == 8 &&
               offsetof(PectinBox, x) == 0 && offsetof(PectinBox, y) == 8 &&
               offsetof(PectinBox, z) == 16 && offsetof(PectinBox, width) == 24 &&
               offsetof(PectinBox, height) == 32 && offsetof(PectinBox, depth) == 40,
               "Metal Region layout");
_Static_assert(sizeof(PectinStrides) == 16 && _Alignof(PectinStrides) == 8 &&
               offsetof(PectinStrides, row) == 0 && offsetof(PectinStrides, plane) == 8,
               "Metal Strides layout");
_Static_assert(sizeof(PectinTransfer) == 64 && _Alignof(PectinTransfer) == 8 &&
               offsetof(PectinTransfer, texture) == 0 && offsetof(PectinTransfer, host) == 16 &&
               offsetof(PectinTransfer, offset) == 32 && offsetof(PectinTransfer, bytes) == 40 &&
               offsetof(PectinTransfer, rows) == 48 && offsetof(PectinTransfer, planes) == 56,
               "Metal Transfer layout");
_Static_assert(sizeof(PectinMetalTexture) == 40 && _Alignof(PectinMetalTexture) == 8 &&
               offsetof(PectinMetalTexture, width) == 0 && offsetof(PectinMetalTexture, height) == 8 &&
               offsetof(PectinMetalTexture, images) == 16 && offsetof(PectinMetalTexture, levels) == 24 &&
               offsetof(PectinMetalTexture, volume) == 32,
               "Metal Texture layout");
_Static_assert(sizeof(PectinMetalBlit) == 80 && _Alignof(PectinMetalBlit) == 8 &&
               offsetof(PectinMetalBlit, width) == 0 && offsetof(PectinMetalBlit, height) == 8 &&
               offsetof(PectinMetalBlit, images) == 16 && offsetof(PectinMetalBlit, first_image) == 24 &&
               offsetof(PectinMetalBlit, columns) == 32 && offsetof(PectinMetalBlit, rows) == 40 &&
               offsetof(PectinMetalBlit, row_bytes) == 48 && offsetof(PectinMetalBlit, error) == 56 &&
               offsetof(PectinMetalBlit, base_image) == 60 && offsetof(PectinMetalBlit, tfu) == 61 &&
               offsetof(PectinMetalBlit, buffer) == 64,
               "Metal Blit layout");
_Static_assert(sizeof(PectinMetalRun) == 32 && _Alignof(PectinMetalRun) == 8 &&
               offsetof(PectinMetalRun, source_level) == 0 && offsetof(PectinMetalRun, destination_level) == 8 &&
               offsetof(PectinMetalRun, levels) == 16 && offsetof(PectinMetalRun, slices) == 24,
               "Metal Run layout");
_Static_assert(sizeof(PectinMetalBufferPlan) == 16 && _Alignof(PectinMetalBufferPlan) == 8 &&
               offsetof(PectinMetalBufferPlan, pitch) == 0 && offsetof(PectinMetalBufferPlan, error) == 8,
               "Metal BufferPlan layout");
_Static_assert(sizeof(PectinMetalBufferRegion) == 32 && _Alignof(PectinMetalBufferRegion) == 8 &&
               offsetof(PectinMetalBufferRegion, strides) == 0 && offsetof(PectinMetalBufferRegion, offset) == 16 &&
               offsetof(PectinMetalBufferRegion, length) == 24, "Metal buffer region");

// A texture-to-texture copy passes NULL. Other copies lend the buffer description until return.
PectinMetalBlit pectin_metal_blit(PectinMetalTexture texture, size_t slice, size_t level, PectinBox box,
                                  PectinBlock block, size_t pixel_bytes, bool two_plane,
                                  const PectinMetalBufferRegion *buffer);
PectinMetalRun pectin_metal_matching_levels(PectinMetalTexture source, PectinMetalTexture destination);
PectinRunError pectin_metal_check_run(PectinMetalRun run, PectinMetalTexture source, PectinMetalTexture destination,
                                      size_t source_slice, size_t destination_slice);

// Use an unchanged successful host plan. The texture starts at the root
// allocation base. Keep both mappings live, readable at the source and
// writable at the destination, with disjoint ranges for each memcpy.
void pectin_metal_copy_rows(const PectinTransfer *plan, void *destination, const void *source, bool upload);
