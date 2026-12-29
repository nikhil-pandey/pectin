#pragma once
#include "copy.h"

enum {
    PectinKernelNativeOnly, PectinKernelClear, PectinKernelCapture, PectinKernelDownsample,
    PectinKernelHDR, PectinKernelBlur, PectinKernelUnknown,
};

typedef struct {
    uint32_t kind;
    int32_t mode;
    bool blend;
} PectinKernel;

typedef struct {
    size_t source_size[2], target_size[2], source_pixel, target_pixel;
    size_t grid[3], group[3];
    bool locked, tint;
} PectinKernelTextures;

typedef struct {
    PectinCopyPlan draw;
    int32_t operation, mode, divide_alpha;
    float exposure, offsets[8], weights[4];
    bool empty, needs_clean;
} PectinKernelPlan;

_Static_assert(sizeof(PectinKernel) == 12 && _Alignof(PectinKernel) == 4 &&
               offsetof(PectinKernel, kind) == 0 && offsetof(PectinKernel, mode) == 4 &&
               offsetof(PectinKernel, blend) == 8, "WindowServer kernel");
_Static_assert(sizeof(PectinKernelTextures) == 104 && _Alignof(PectinKernelTextures) == 8 &&
               offsetof(PectinKernelTextures, source_size) == 0 && offsetof(PectinKernelTextures, target_size) == 16 &&
               offsetof(PectinKernelTextures, source_pixel) == 32 && offsetof(PectinKernelTextures, target_pixel) == 40 &&
               offsetof(PectinKernelTextures, grid) == 48 && offsetof(PectinKernelTextures, group) == 72 &&
               offsetof(PectinKernelTextures, locked) == 96 && offsetof(PectinKernelTextures, tint) == 97,
               "WindowServer kernel textures");
_Static_assert(sizeof(PectinKernelPlan) == 120 && _Alignof(PectinKernelPlan) == 4 &&
               offsetof(PectinKernelPlan, draw) == 0 && offsetof(PectinKernelPlan, operation) == 52 &&
               offsetof(PectinKernelPlan, mode) == 56 && offsetof(PectinKernelPlan, divide_alpha) == 60 &&
               offsetof(PectinKernelPlan, exposure) == 64 && offsetof(PectinKernelPlan, offsets) == 68 &&
               offsetof(PectinKernelPlan, weights) == 100 && offsetof(PectinKernelPlan, empty) == 116 &&
               offsetof(PectinKernelPlan, needs_clean) == 117, "WindowServer kernel plan");

PectinKernel pectin_metal_kernel(const char *name);

/* Return the unmodified kernel and lend live bindings of the advertised
 * lengths or NULL. Unaligned reads require these initialized byte ranges.
 * Capture uses 0..8 and 16..64, downsample omits 32..48 and optionally
 * reads 0..52 at slot 9. HDR reads slot 9's mode at 48..52 before its
 * first 48 bytes, then reads 0..32 and 48..84 at slot 0. Blur reads 96..112,
 * 116..136, 144..168, 176 and 180..184. Its first 96 bytes stay opaque.
 * Lend separate exclusive storage for six vertices. Only a nonzero,
 * nonempty operation initializes this output. No input is retained. */
PectinKernelPlan pectin_metal_kernel_plan(PectinKernel, PectinKernelTextures,
                                          const uint8_t *, size_t, const uint8_t *, size_t, struct mfws_vertex *);
