#pragma once
/* Private to PectinV3DComputeCommandEncoder. Keep all encoder bindings
 * retained and unchanged until return. The projections read only native
 * ivars. A private root lends its live, stable BO handle for one read. */
#include "recording.h"

typedef struct {
    const uint32_t *handle;
    bool surface, parent;
} PectinDispatchTexture;

typedef struct {
    uint32_t handles[47], count;
    bool known;
} PectinDispatchFlush;

typedef struct {
    uint32_t groups[3], group_size[3], threads[3], lengths[31];
    uint32_t image_width, image_height;
    bool over_limit, nonempty;
} PectinAirLaunch;

typedef enum : uint8_t {
    PectinDispatchSkip, PectinDispatchStale, PectinDispatchCheckSeed, PectinDispatchWriteMirror, PectinDispatchWriteGpu
} PectinDispatchAction;

typedef struct {
    PectinDispatchAction actions[16];
    bool clean_writes;
} PectinAirCompletion;

typedef struct {
    uint32_t addresses[3], handles[3], groups;
    uint8_t slot, bytes;
    bool saxpy, run;
} PectinBuiltinLaunch;

_Static_assert(sizeof(PectinDispatchTexture) == 16 && _Alignof(PectinDispatchTexture) == 8 &&
               offsetof(PectinDispatchTexture, handle) == 0 && offsetof(PectinDispatchTexture, surface) == 8 &&
               offsetof(PectinDispatchTexture, parent) == 9, "Metal compute texture root");
_Static_assert(sizeof(PectinDispatchFlush) == 196 && _Alignof(PectinDispatchFlush) == 4 &&
               offsetof(PectinDispatchFlush, handles) == 0 && offsetof(PectinDispatchFlush, count) == 188 &&
               offsetof(PectinDispatchFlush, known) == 192, "Metal compute flush");
_Static_assert(sizeof(MTLSize) == 24 && _Alignof(MTLSize) == 8 &&
               offsetof(MTLSize, width) == 0 && offsetof(MTLSize, height) == 8 && offsetof(MTLSize, depth) == 16,
               "Metal dispatch size");
_Static_assert(sizeof(PectinAirLaunch) == 172 && _Alignof(PectinAirLaunch) == 4 && MFCS_MAX_TG_BUFFERS == 31 &&
               offsetof(PectinAirLaunch, groups) == 0 && offsetof(PectinAirLaunch, group_size) == 12 &&
               offsetof(PectinAirLaunch, threads) == 24 && offsetof(PectinAirLaunch, lengths) == 36 &&
               offsetof(PectinAirLaunch, image_width) == 160 && offsetof(PectinAirLaunch, image_height) == 164 &&
               offsetof(PectinAirLaunch, over_limit) == 168 && offsetof(PectinAirLaunch, nonempty) == 169,
               "Metal AIR launch");
_Static_assert(sizeof(PectinDispatchAction) == 1 && PectinDispatchSkip == 0 && PectinDispatchStale == 1 &&
               PectinDispatchCheckSeed == 2 && PectinDispatchWriteMirror == 3 && PectinDispatchWriteGpu == 4 &&
               sizeof(PectinAirCompletion) == 17 && _Alignof(PectinAirCompletion) == 1 &&
               offsetof(PectinAirCompletion, actions) == 0 && offsetof(PectinAirCompletion, clean_writes) == 16,
               "Metal AIR texture completion");
_Static_assert(sizeof(PectinBuiltinLaunch) == 32 && _Alignof(PectinBuiltinLaunch) == 4 &&
               offsetof(PectinBuiltinLaunch, addresses) == 0 && offsetof(PectinBuiltinLaunch, handles) == 12 &&
               offsetof(PectinBuiltinLaunch, groups) == 24 && offsetof(PectinBuiltinLaunch, slot) == 28 &&
               offsetof(PectinBuiltinLaunch, bytes) == 29 && offsetof(PectinBuiltinLaunch, saxpy) == 30 &&
               offsetof(PectinBuiltinLaunch, run) == 31, "Metal built-in launch");

PectinDispatchFlush pectin_metal_dispatch_flush(bool indirect, PectinV3DTexture *const (*)[16],
    PectinV3DBuffer *const (*)[31], const NSUInteger (*)[31], PectinDispatchTexture (*)(PectinV3DTexture *),
    PectinMetalBacking (*)(PectinV3DBuffer *));
MTLSize pectin_metal_dispatch_grid(MTLSize threads, MTLSize group);
PectinAirLaunch pectin_metal_air_launch(MTLSize grid, MTLSize group, const MTLSize *threads, NSUInteger limit,
    const NSUInteger (*)[31], NSUInteger image_width, NSUInteger image_height);
PectinAirCompletion pectin_metal_air_complete(uint32_t writes, uint32_t mirrors, bool success, bool window_server);
/* The selected inline binding supplies an initialized element count.
 * The encoder copies the requested prefix, including any opaque bytes. */
PectinBuiltinLaunch pectin_metal_builtin_launch(const char *name, NSUInteger width, PectinV3DBuffer *const (*)[31],
    PectinMetalBacking (*)(PectinV3DBuffer *), const NSUInteger (*)[12], const uint8_t (*)[256]);
