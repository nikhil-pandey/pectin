#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint32_t reason, detail;
} PectinSurfaceAdmission;

typedef struct {
    size_t pixel, width, height, pitch, length;
    size_t chroma_width, chroma_height, second_pitch, second_length;
    bool second, ordered, target, parent;
} PectinSurfaceImage;

typedef enum : uint8_t {
    PectinSurfaceReject, PectinSurfaceStage, PectinSurfaceBuffer, PectinSurfaceTexture,
} PectinSurfaceKind;

typedef struct {
    size_t bytes, second_bytes;
    uint32_t stage_length;
    int32_t format;
    uint32_t bpp, why;
    PectinSurfaceKind query;
    bool matrix, chroma, second, target;
} PectinSurfaceLayout;

typedef struct {
    size_t offset, length;
    uintptr_t base, first, second;
    size_t allocation, root_length;
    uint32_t handle, address;
} PectinSurfaceStorage;

typedef struct {
    uint32_t offset, length, second_offset;
    uint8_t why;
    PectinSurfaceKind kind;
} PectinSurfaceBinding;

_Static_assert(sizeof(PectinSurfaceKind) == 1, "WindowServer surface backing");
_Static_assert(sizeof(PectinSurfaceAdmission) == 8 && _Alignof(PectinSurfaceAdmission) == 4 &&
               offsetof(PectinSurfaceAdmission, reason) == 0 && offsetof(PectinSurfaceAdmission, detail) == 4,
               "WindowServer surface admission");
_Static_assert(sizeof(PectinSurfaceImage) == 80 && _Alignof(PectinSurfaceImage) == 8 &&
               offsetof(PectinSurfaceImage, pixel) == 0 && offsetof(PectinSurfaceImage, width) == 8 &&
               offsetof(PectinSurfaceImage, height) == 16 && offsetof(PectinSurfaceImage, pitch) == 24 &&
               offsetof(PectinSurfaceImage, length) == 32 && offsetof(PectinSurfaceImage, chroma_width) == 40 &&
               offsetof(PectinSurfaceImage, chroma_height) == 48 && offsetof(PectinSurfaceImage, second_pitch) == 56 &&
               offsetof(PectinSurfaceImage, second_length) == 64 && offsetof(PectinSurfaceImage, second) == 72 &&
               offsetof(PectinSurfaceImage, ordered) == 73 && offsetof(PectinSurfaceImage, target) == 74 &&
               offsetof(PectinSurfaceImage, parent) == 75,
               "WindowServer surface image");
_Static_assert(sizeof(PectinSurfaceLayout) == 40 && _Alignof(PectinSurfaceLayout) == 8 &&
               offsetof(PectinSurfaceLayout, bytes) == 0 && offsetof(PectinSurfaceLayout, second_bytes) == 8 &&
               offsetof(PectinSurfaceLayout, stage_length) == 16 && offsetof(PectinSurfaceLayout, format) == 20 &&
               offsetof(PectinSurfaceLayout, bpp) == 24 && offsetof(PectinSurfaceLayout, why) == 28 &&
               offsetof(PectinSurfaceLayout, query) == 32 && offsetof(PectinSurfaceLayout, matrix) == 33 &&
               offsetof(PectinSurfaceLayout, chroma) == 34 && offsetof(PectinSurfaceLayout, second) == 35 &&
               offsetof(PectinSurfaceLayout, target) == 36,
               "WindowServer surface layout");
_Static_assert(sizeof(PectinSurfaceStorage) == 64 && _Alignof(PectinSurfaceStorage) == 8 &&
               offsetof(PectinSurfaceStorage, offset) == 0 && offsetof(PectinSurfaceStorage, length) == 8 &&
               offsetof(PectinSurfaceStorage, base) == 16 && offsetof(PectinSurfaceStorage, first) == 24 &&
               offsetof(PectinSurfaceStorage, second) == 32 && offsetof(PectinSurfaceStorage, allocation) == 40 &&
               offsetof(PectinSurfaceStorage, root_length) == 48 && offsetof(PectinSurfaceStorage, handle) == 56 &&
               offsetof(PectinSurfaceStorage, address) == 60,
               "WindowServer surface storage");
_Static_assert(sizeof(PectinSurfaceBinding) == 16 && _Alignof(PectinSurfaceBinding) == 4 &&
               offsetof(PectinSurfaceBinding, offset) == 0 && offsetof(PectinSurfaceBinding, length) == 4 &&
               offsetof(PectinSurfaceBinding, second_offset) == 8 && offsetof(PectinSurfaceBinding, why) == 12 &&
               offsetof(PectinSurfaceBinding, kind) == 13,
               "WindowServer surface binding");

PectinSurfaceAdmission pectin_metal_surface_admit(size_t pixel, bool target, bool present, bool second, bool alias);
PectinSurfaceLayout pectin_metal_surface_layout(PectinSurfaceImage image);
/* Return the unmodified successful layout. Storage addresses are copied
 * for range checks only. The encoder retains the actual pointers. */
PectinSurfaceBinding pectin_metal_surface_bind(PectinSurfaceLayout layout, PectinSurfaceStorage storage);
