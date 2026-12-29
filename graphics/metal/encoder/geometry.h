#pragma once
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include <string.h>

// The generic QuartzCore vertex function pulls records from slot 1.
// Configuration byte 2 selects the layout. Vertex constant fc_base_color
// (index 1) selects normalized bytes instead of half precision.
typedef enum { PECTIN_SURFACE_VERTEX, PECTIN_LINE_VERTEX, PECTIN_POINT_VERTEX } PectinVertexKind;
typedef struct PectinGeometry {
    PectinVertexKind kind;
    unsigned stride, colorOffset;
    bool packed;
} PectinGeometry;

#ifndef PECTIN_METAL_RENDER_REFERENCE
#include "../../../crates/graphics-metal/native/encoder.h"
_Static_assert(sizeof(PectinGeometry) == 16 && _Alignof(PectinGeometry) == 4 &&
               offsetof(PectinGeometry, kind) == 0 && offsetof(PectinGeometry, stride) == 4 &&
               offsetof(PectinGeometry, colorOffset) == 8 && offsetof(PectinGeometry, packed) == 12 &&
               PECTIN_SURFACE_VERTEX == 0 && PECTIN_LINE_VERTEX == 1 && PECTIN_POINT_VERTEX == 2,
               "Metal vertex layout");
#endif

#if defined(PECTIN_METAL_RENDER_REFERENCE) || defined(PECTIN_METAL_VERTEX_COMPARISON)
static inline PectinGeometry pectin_geometry(const uint8_t *config, size_t length, bool packed) {
    if (!config || length < 3) return (PectinGeometry){0};
#ifndef PECTIN_METAL_RENDER_REFERENCE
    return pectin_metal_geometry(config[2], packed);
#else
    switch (config[2]) {
        case PECTIN_SURFACE_VERTEX: return (PectinGeometry){PECTIN_SURFACE_VERTEX, 48, 32, packed};
        case PECTIN_LINE_VERTEX: return (PectinGeometry){PECTIN_LINE_VERTEX, packed ? 12u : 16u, 8, packed};
        case PECTIN_POINT_VERTEX: return (PectinGeometry){PECTIN_POINT_VERTEX, 16, 12, true};
        default: return (PectinGeometry){0};
    }
#endif
}

static inline const uint8_t *pectin_record_at(PectinGeometry layout, const uint8_t *base,
                                               size_t bytes, size_t index) {
#ifndef PECTIN_METAL_RENDER_REFERENCE
    if (!base) return NULL;
    const PectinMetalRecord record = pectin_metal_record(bytes, 0, index, layout.stride, layout.stride);
    return record.valid ? base + record.offset : NULL;
#else
    if (!base || !layout.stride || index >= bytes / layout.stride) return NULL;
    return base + index * layout.stride;
#endif
}

static inline bool pectin_vertex(PectinGeometry layout, const uint8_t *base, size_t bytes,
                                 size_t index, float pos[4], float uv0[2], float uv1[2], float color[4]) {
#ifndef PECTIN_METAL_RENDER_REFERENCE
    const PectinMetalVertex vertex = pectin_metal_vertex(layout, base, bytes, index);
    if (!vertex.valid) return false;
    memcpy(pos, vertex.position, sizeof(vertex.position));
    memcpy(uv0, vertex.texture0, sizeof(vertex.texture0));
    memcpy(uv1, vertex.texture1, sizeof(vertex.texture1));
    memcpy(color, vertex.color, sizeof(vertex.color));
    return true;
#else
    const uint8_t *v = pectin_record_at(layout, base, bytes, index);
    if (!v) return false;
    if (layout.kind == PECTIN_SURFACE_VERTEX) {
        memcpy(pos, v, 16);
        memcpy(uv0, v + 16, 8);
        memcpy(uv1, v + 24, 8);
    } else {
        memcpy(pos, v, 8);
        pos[2] = 0;
        pos[3] = 1;
        uv0[0] = uv0[1] = uv1[0] = uv1[1] = 0;
    }
    const uint8_t *c = v + layout.colorOffset;
    if (layout.packed) {
        for (int i = 0; i < 4; ++i) color[i] = c[i] * (1.0f / 255.0f);
    } else {
        _Float16 channels[4];
        memcpy(channels, c, sizeof(channels));
        for (int i = 0; i < 4; ++i) color[i] = channels[i];
    }
    return true;
#endif
}

static inline float pectin_point_size(PectinGeometry layout, const uint8_t *base, size_t bytes,
                                      size_t index) {
#ifndef PECTIN_METAL_RENDER_REFERENCE
    return pectin_metal_point_size(layout, base, bytes, index);
#else
    const uint8_t *v = pectin_record_at(layout, base, bytes, index);
    float size = 0;
    if (v && layout.kind == PECTIN_POINT_VERTEX) memcpy(&size, v + 8, sizeof(size));
    return size;
#endif
}
#endif
