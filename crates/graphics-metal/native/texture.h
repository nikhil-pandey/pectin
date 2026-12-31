#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// pixels.h supplies nonzero texels per block. Pass the full Metal pixel format
// so Rust can distinguish single and combined stencil images at every level.
typedef struct {
    size_t width, height, bytes, format;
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
               offsetof(PectinMetalBlock, bytes) == 16 && offsetof(PectinMetalBlock, format) == 24,
               "Metal block layout");
_Static_assert(sizeof(PectinMetalImage) == 16 && _Alignof(PectinMetalImage) == 8 &&
               offsetof(PectinMetalImage, pitch) == 0 && offsetof(PectinMetalImage, bytes) == 8,
               "Metal image layout");
_Static_assert(sizeof(PectinMetalMipChain) == 256 && _Alignof(PectinMetalMipChain) == 8 &&
               offsetof(PectinMetalMipChain, levels) == 0 && offsetof(PectinMetalMipChain, bytes) == 8 &&
               offsetof(PectinMetalMipChain, offsets) == 16 && offsetof(PectinMetalMipChain, pitches) == 136,
               "Metal mip layout");

PectinMetalImage pectin_metal_texture_image(PectinMetalBlock block, size_t width, size_t height, bool multisample);
PectinMetalMipChain pectin_metal_texture_mips(PectinMetalBlock block, PectinMetalImage base, size_t width,
                                           size_t height, size_t depth, size_t images, size_t requested);
bool pectin_metal_prefers_gpu(size_t width, size_t height, size_t format, size_t bytes, size_t images,
                              size_t levels, bool window_server, bool target);

typedef struct {
    float kr, kb;
    uint8_t order;
    bool raw, full, unknown_matrix;
} PectinMetalYcc;

_Static_assert(sizeof(PectinMetalYcc) == 12 && _Alignof(PectinMetalYcc) == 4 &&
               offsetof(PectinMetalYcc, kr) == 0 && offsetof(PectinMetalYcc, kb) == 4 &&
               offsetof(PectinMetalYcc, order) == 8 && offsetof(PectinMetalYcc, raw) == 9 &&
               offsetof(PectinMetalYcc, full) == 10 && offsetof(PectinMetalYcc, unknown_matrix) == 11,
               "Metal Y'CbCr sampling description");

PectinMetalYcc pectin_metal_ycc_format(size_t format, uint32_t surface_format);
// Pass the format result and a borrowed NUL-terminated matrix name, or NULL if absent.
PectinMetalYcc pectin_metal_ycc_matrix(PectinMetalYcc, uint32_t surface_format, const char *name);

// Locked IOSurface plane geometry. Rust compares the integer addresses of x420
// buffers only. The Metal texture keeps the lock and the original pointers.
typedef struct {
    size_t width, height, pitch;
} PectinMetalPlane;

typedef struct {
    size_t width, height;
} PectinMetalExtent;

typedef enum : uint8_t {
    PectinMetalNoSecond, PectinMetalAlpha, PectinMetalChroma8, PectinMetalChroma16,
} PectinMetalSecondPlane;

typedef struct {
    size_t bytes;
    PectinMetalExtent chroma;
    bool valid;
} PectinMetalSecondImage;

_Static_assert(sizeof(PectinMetalPlane) == 24 && _Alignof(PectinMetalPlane) == 8 &&
               offsetof(PectinMetalPlane, width) == 0 && offsetof(PectinMetalPlane, height) == 8 &&
               offsetof(PectinMetalPlane, pitch) == 16, "Metal IOSurface plane");
_Static_assert(sizeof(PectinMetalExtent) == 16 && _Alignof(PectinMetalExtent) == 8 &&
               offsetof(PectinMetalExtent, width) == 0 && offsetof(PectinMetalExtent, height) == 8,
               "Metal IOSurface crop");
_Static_assert(sizeof(PectinMetalSecondPlane) == 1 && sizeof(PectinMetalSecondImage) == 32 &&
               _Alignof(PectinMetalSecondImage) == 8 && offsetof(PectinMetalSecondImage, bytes) == 0 &&
               offsetof(PectinMetalSecondImage, chroma) == 8 && offsetof(PectinMetalSecondImage, valid) == 24,
               "Metal IOSurface second plane");

bool pectin_metal_x420_layout(PectinMetalPlane, uintptr_t root, uintptr_t base, size_t allocation,
                               size_t element, size_t bpp, PectinMetalExtent crop);
PectinMetalImage pectin_metal_plane_image(PectinMetalPlane, size_t allocation, size_t bpp, size_t planes);
PectinMetalExtent pectin_metal_plane_crop(PectinMetalPlane, PectinMetalExtent requested);
PectinMetalSecondPlane pectin_metal_second_plane(size_t planes, size_t index, size_t format, uint8_t order);
// Pass the unmodified result of pectin_metal_second_plane.
PectinMetalSecondImage pectin_metal_second_image(PectinMetalSecondPlane, PectinMetalPlane first,
                                                 PectinMetalExtent crop, PectinMetalPlane second);

// Texture type fields are MTLTextureType values. The compositor sample
// restriction and the WindowServer-only format use different device flags.
typedef struct {
    size_t kind, depth, array_length, samples, format, levels;
    bool iosurface, compositor, window_server, compressed, texel_format, pvrtc;
} PectinMetalDescriptor;

typedef enum {
    PectinMetalAccepted,
    PectinMetalMultisampleArray,
    PectinMetalCompositorSamples,
    PectinMetalSampleCount,
    PectinMetalTypeSamples,
    PectinMetalMultisampleLevels,
    PectinMetalBlockFormat,
    PectinMetalUnsupportedType,
    PectinMetalSurfaceType,
    PectinMetalDepth,
    PectinMetalArrayLength,
    PectinMetalSurfaceFormat,
    PectinMetalUnknownFormat,
} PectinMetalRefusal;

typedef struct {
    PectinMetalRefusal refusal;
    bool check_pvrtc, check_swizzle;
} PectinMetalCheck;

typedef struct {
    size_t dimension, dimension_2d, dimension_3d, layers;
} PectinMetalLimits;

typedef struct {
    size_t dimension, layers;
} PectinMetalSizeCheck;

typedef struct {
    size_t kind, format, levels, images, base_level, base_slice;
    uint32_t swizzle;
} PectinMetalParent;

typedef struct {
    size_t format, width, height, depth, levels;
    size_t offsets[15], pitches[15];
} PectinMetalRoot;

typedef struct {
    size_t kind, format, level, levels, slice, slices;
    uint32_t swizzle;
    uint8_t block_height; // nonzero from pixels.h
    bool same_block, texel_format, pvrtc, same_size;
} PectinMetalRequest;

typedef struct {
    size_t width, height, depth, images, base_level, base_slice, base_offset;
    uint32_t swizzle;
    bool reuse;
    PectinMetalMipChain mips; // bytes describes one image at the view's first level
} PectinMetalView;

typedef struct {
    const char *refusal; // static, NULL on success
    PectinMetalView view;
} PectinMetalViewResult;

_Static_assert(sizeof(PectinMetalDescriptor) == 56 && _Alignof(PectinMetalDescriptor) == 8 &&
               offsetof(PectinMetalDescriptor, kind) == 0 && offsetof(PectinMetalDescriptor, depth) == 8 &&
               offsetof(PectinMetalDescriptor, array_length) == 16 && offsetof(PectinMetalDescriptor, samples) == 24 &&
               offsetof(PectinMetalDescriptor, format) == 32 && offsetof(PectinMetalDescriptor, levels) == 40 &&
               offsetof(PectinMetalDescriptor, iosurface) == 48 && offsetof(PectinMetalDescriptor, compositor) == 49 &&
               offsetof(PectinMetalDescriptor, window_server) == 50 && offsetof(PectinMetalDescriptor, compressed) == 51 &&
               offsetof(PectinMetalDescriptor, texel_format) == 52 && offsetof(PectinMetalDescriptor, pvrtc) == 53,
               "Metal Descriptor layout");
_Static_assert(sizeof(PectinMetalCheck) == 8 && _Alignof(PectinMetalCheck) == 4 &&
               offsetof(PectinMetalCheck, refusal) == 0 && offsetof(PectinMetalCheck, check_pvrtc) == 4 &&
               offsetof(PectinMetalCheck, check_swizzle) == 5,
               "Metal Check layout");
_Static_assert(sizeof(PectinMetalLimits) == 32 && _Alignof(PectinMetalLimits) == 8 &&
               offsetof(PectinMetalLimits, dimension) == 0 && offsetof(PectinMetalLimits, dimension_2d) == 8 &&
               offsetof(PectinMetalLimits, dimension_3d) == 16 && offsetof(PectinMetalLimits, layers) == 24,
               "Metal Limits layout");
_Static_assert(sizeof(PectinMetalSizeCheck) == 16 && _Alignof(PectinMetalSizeCheck) == 8 &&
               offsetof(PectinMetalSizeCheck, dimension) == 0 && offsetof(PectinMetalSizeCheck, layers) == 8,
               "Metal SizeCheck layout");
_Static_assert(sizeof(PectinMetalParent) == 56 && _Alignof(PectinMetalParent) == 8 &&
               offsetof(PectinMetalParent, kind) == 0 && offsetof(PectinMetalParent, format) == 8 &&
               offsetof(PectinMetalParent, levels) == 16 && offsetof(PectinMetalParent, images) == 24 &&
               offsetof(PectinMetalParent, base_level) == 32 && offsetof(PectinMetalParent, base_slice) == 40 &&
               offsetof(PectinMetalParent, swizzle) == 48,
               "Metal Parent layout");
_Static_assert(sizeof(PectinMetalRoot) == 280 && _Alignof(PectinMetalRoot) == 8 &&
               offsetof(PectinMetalRoot, format) == 0 && offsetof(PectinMetalRoot, width) == 8 &&
               offsetof(PectinMetalRoot, height) == 16 && offsetof(PectinMetalRoot, depth) == 24 &&
               offsetof(PectinMetalRoot, levels) == 32 && offsetof(PectinMetalRoot, offsets) == 40 &&
               offsetof(PectinMetalRoot, pitches) == 160,
               "Metal Root layout");
_Static_assert(sizeof(PectinMetalRequest) == 64 && _Alignof(PectinMetalRequest) == 8 &&
               offsetof(PectinMetalRequest, kind) == 0 && offsetof(PectinMetalRequest, format) == 8 &&
               offsetof(PectinMetalRequest, level) == 16 && offsetof(PectinMetalRequest, levels) == 24 &&
               offsetof(PectinMetalRequest, slice) == 32 && offsetof(PectinMetalRequest, slices) == 40 &&
               offsetof(PectinMetalRequest, swizzle) == 48 && offsetof(PectinMetalRequest, block_height) == 52 &&
               offsetof(PectinMetalRequest, same_block) == 53 && offsetof(PectinMetalRequest, texel_format) == 54 &&
               offsetof(PectinMetalRequest, pvrtc) == 55 && offsetof(PectinMetalRequest, same_size) == 56,
               "Metal Request layout");
_Static_assert(sizeof(PectinMetalView) == 320 && _Alignof(PectinMetalView) == 8 &&
               offsetof(PectinMetalView, width) == 0 && offsetof(PectinMetalView, height) == 8 &&
               offsetof(PectinMetalView, depth) == 16 && offsetof(PectinMetalView, images) == 24 &&
               offsetof(PectinMetalView, base_level) == 32 && offsetof(PectinMetalView, base_slice) == 40 &&
               offsetof(PectinMetalView, base_offset) == 48 && offsetof(PectinMetalView, swizzle) == 56 &&
               offsetof(PectinMetalView, reuse) == 60 && offsetof(PectinMetalView, mips) == 64,
               "Metal View layout");
_Static_assert(sizeof(PectinMetalViewResult) == 328 && _Alignof(PectinMetalViewResult) == 8 &&
               offsetof(PectinMetalViewResult, refusal) == 0 && offsetof(PectinMetalViewResult, view) == 8,
               "Metal ViewResult layout");

uint32_t pectin_metal_swizzle(uint32_t swizzle);
PectinMetalCheck pectin_metal_descriptor(PectinMetalDescriptor descriptor);
extern const PectinMetalLimits pectin_metal_texture_limits;
PectinMetalSizeCheck pectin_metal_size(PectinMetalLimits limits, size_t kind, size_t width, size_t height,
                                       size_t depth, size_t layers);
PectinMetalViewResult pectin_metal_view(PectinMetalParent parent, PectinMetalRoot root, PectinMetalRequest request);
