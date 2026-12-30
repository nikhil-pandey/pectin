#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef enum {
    PectinAttachmentImageOK, PectinAttachmentVolumeSlice, PectinAttachmentDepthPlane,
    PectinAttachmentImageRange, PectinAttachmentLayers,
} PectinAttachmentImageError;

typedef struct {
    size_t index;
    PectinAttachmentImageError error;
} PectinAttachmentImage;

typedef enum {
    PectinAttachmentActionOK, PectinAttachmentDepthStencilResolve, PectinAttachmentSingleSampleResolve,
    PectinAttachmentMissingResolve,
} PectinAttachmentActionError;

typedef struct {
    uint32_t samples;
    bool store, resolve;
    PectinAttachmentActionError error;
} PectinAttachmentAction;

typedef enum : uint8_t {
    PectinColorIgnore, PectinColorApply, PectinColorMissingAttachment, PectinColorSingleSampleResolve,
} PectinColorChange;

typedef struct {
    PectinColorChange change;
    bool store, resolve;
    uint8_t shader_resolve;
} PectinColorStore;

typedef enum : uint8_t {
    PectinAspectIgnore, PectinAspectUnsupportedResolve, PectinAspectStore, PectinAspectDiscard,
} PectinAspectChange;

typedef struct {
    uint32_t width, height, samples, pixel_format;
    uint8_t slot;
    bool target, resolve;
} PectinMetalAttachment;

typedef struct {
    uint32_t width, height, samples;
    bool mismatch;
    uint8_t shader_bit, resolve_bit;
} PectinMetalPass;

_Static_assert(sizeof(PectinAttachmentImageError) == 4 && sizeof(PectinAttachmentActionError) == 4,
               "Metal attachment errors");
_Static_assert(sizeof(PectinAttachmentImage) == 16 && _Alignof(PectinAttachmentImage) == 8 &&
               offsetof(PectinAttachmentImage, index) == 0 && offsetof(PectinAttachmentImage, error) == 8,
               "Metal attachment image");
_Static_assert(sizeof(PectinAttachmentAction) == 12 && _Alignof(PectinAttachmentAction) == 4 &&
               offsetof(PectinAttachmentAction, samples) == 0 && offsetof(PectinAttachmentAction, store) == 4 &&
               offsetof(PectinAttachmentAction, resolve) == 5 && offsetof(PectinAttachmentAction, error) == 8,
               "Metal attachment action");
_Static_assert(sizeof(PectinColorStore) == 4 && _Alignof(PectinColorStore) == 1 &&
               offsetof(PectinColorStore, change) == 0 && offsetof(PectinColorStore, store) == 1 &&
               offsetof(PectinColorStore, resolve) == 2 && offsetof(PectinColorStore, shader_resolve) == 3 &&
               sizeof(PectinAspectChange) == 1, "Metal late store actions");
_Static_assert(sizeof(PectinMetalAttachment) == 20 && _Alignof(PectinMetalAttachment) == 4 &&
               offsetof(PectinMetalAttachment, width) == 0 && offsetof(PectinMetalAttachment, height) == 4 &&
               offsetof(PectinMetalAttachment, samples) == 8 && offsetof(PectinMetalAttachment, pixel_format) == 12 &&
               offsetof(PectinMetalAttachment, slot) == 16 && offsetof(PectinMetalAttachment, target) == 17 &&
               offsetof(PectinMetalAttachment, resolve) == 18, "Metal pass attachment");
_Static_assert(sizeof(PectinMetalPass) == 16 && _Alignof(PectinMetalPass) == 4 &&
               offsetof(PectinMetalPass, width) == 0 && offsetof(PectinMetalPass, height) == 4 &&
               offsetof(PectinMetalPass, samples) == 8 && offsetof(PectinMetalPass, mismatch) == 12 &&
               offsetof(PectinMetalPass, shader_bit) == 13 && offsetof(PectinMetalPass, resolve_bit) == 14,
               "Metal pass size and samples");

PectinAttachmentImage pectin_metal_attachment_image(size_t images, bool volume, size_t level,
                                                     size_t slice, size_t plane, size_t layers);
PectinAttachmentAction pectin_metal_attachment_action(bool color, bool multisample, bool target, size_t store);
PectinColorStore pectin_metal_color_store(size_t action, bool bound, uint32_t samples,
                                         uint8_t shader_bit, uint8_t shader_resolve);
PectinAspectChange pectin_metal_aspect_store(size_t action, bool bound);
PectinMetalPass pectin_metal_pass_attachment(PectinMetalPass pass, PectinMetalAttachment attachment);
