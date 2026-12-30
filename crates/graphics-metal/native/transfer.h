#pragma once

// Included by graphics/metal/transfer.h after its value types. Block dimensions
// come from pixels.h. All texture and buffer memory stays in Objective-C.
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
#ifndef PECTIN_METAL_TEXTURE_REFERENCE
    bool base_image, tfu;
    PectinMetalBufferPlan buffer;
#endif
} PectinMetalBlit;

#ifndef PECTIN_METAL_TEXTURE_REFERENCE
_Static_assert(sizeof(PectinBlitError) == 4 && sizeof(PectinRunError) == 4 && sizeof(PectinBufferError) == 4,
               "Metal blit errors");
_Static_assert(sizeof(PectinBlock) == 2 && _Alignof(PectinBlock) == 1 &&
               offsetof(PectinBlock, width) == 0 && offsetof(PectinBlock, height) == 1,
               "Metal BlockSize layout");
_Static_assert(sizeof(PectinLevel) == 56 && _Alignof(PectinLevel) == 8 &&
               offsetof(PectinLevel, capacity) == 0 && offsetof(PectinLevel, offset) == 8 &&
               offsetof(PectinLevel, pitch) == 16 && offsetof(PectinLevel, pixelBytes) == 24 &&
               offsetof(PectinLevel, width) == 32 && offsetof(PectinLevel, height) == 40 &&
               offsetof(PectinLevel, planes) == 48,
               "Metal Level layout");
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

#ifdef PECTIN_METAL_TRANSFER_COMPARISON
typedef struct {
    PectinLevel level;
    PectinBox box;
} PectinMetalBlocks;

_Static_assert(sizeof(PectinMetalBlocks) == 104 && _Alignof(PectinMetalBlocks) == 8 &&
               offsetof(PectinMetalBlocks, level) == 0 && offsetof(PectinMetalBlocks, box) == 56,
               "Metal Blocks layout");

PectinMetalBlocks pectin_metal_blocks(PectinLevel level, PectinBox box, PectinBlock block);
PectinTransfer pectin_metal_transfer(PectinLevel level, PectinBox box, PectinStrides host);
bool pectin_metal_block_range(size_t origin, size_t extent, size_t limit, size_t side);

static inline int pectin_block_range(size_t origin, size_t extent, size_t limit, size_t side) {
    return pectin_metal_block_range(origin, extent, limit, side);
}

static inline int pectin_block_region(PectinLevel *level, PectinBox *box, PectinBlock block) {
    PectinMetalBlocks result = pectin_metal_blocks(*level, *box, block);
    if (!result.box.width) return 0;
    *level = result.level;
    *box = result.box;
    return 1;
}

static inline int pectin_transfer_plan(PectinLevel level, PectinBox box, PectinStrides host, PectinTransfer *out) {
    PectinTransfer plan = pectin_metal_transfer(level, box, host);
    if (!plan.bytes) return 0;
    *out = plan;
    return 1;
}
#endif
#endif
