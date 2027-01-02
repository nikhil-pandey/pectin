#pragma once
#include "draw.h"

#include <broadcom/common/v3d_tfu.h>

// Geometry shared by allocation, texture formatting and sampling of RGBA8.
// A UIF block contains four 4x4 utiles. A column spans four blocks.
typedef struct {
    uint32_t width, height, last_level;
    uint32_t rows;
    bool xor_rows;
} PectinTexture;

typedef struct {
    uint32_t base, bytes;
} PectinSurface;

#include "../../../crates/graphics-metal/native/fixed_texture.h"

static inline bool pectin_upload_texture(mach_port_t connection, PectinTexture t,
                                          uint32_t source, uint32_t destination, uint32_t pitch) {
    if (!connection || !source || !destination || !t.width || !t.height) return false;
    const PectinTfuJob request = pectin_transfer(t, source, destination, pitch);
    uint64_t elapsed;
    uint32_t count = 1;
    return IOConnectCallMethod(connection, PECTIN_SUBMIT_TFU, NULL, 0, &request, sizeof request,
                               &elapsed, &count, NULL, NULL) == KERN_SUCCESS;
}
