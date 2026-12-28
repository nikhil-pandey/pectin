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

typedef struct {
    uint32_t width, height, samples;
    bool mismatch;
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
_Static_assert(sizeof(PectinMetalPass) == 16 && _Alignof(PectinMetalPass) == 4 &&
               offsetof(PectinMetalPass, width) == 0 && offsetof(PectinMetalPass, height) == 4 &&
               offsetof(PectinMetalPass, samples) == 8 && offsetof(PectinMetalPass, mismatch) == 12,
               "Metal pass size and samples");

PectinAttachmentImage pectin_metal_attachment_image(size_t images, bool volume, size_t level,
                                                     size_t slice, size_t plane, size_t layers);
PectinAttachmentAction pectin_metal_attachment_action(bool color, bool multisample, bool target, size_t store);
PectinMetalPass pectin_metal_pass_attachment(PectinMetalPass pass, uint32_t samples, bool bound,
                                            uint32_t width, uint32_t height);
