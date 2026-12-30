#pragma once

#include <stddef.h>
#include <stdbool.h>
#include <stdint.h>

// Include after encoder/geometry.h. All buffers are borrowed for one call.
struct RvVert;
typedef struct {
    const uint8_t *base;
    size_t length;
} PectinVertexBuffer;

typedef struct {
    size_t count, index_bytes, index_type;
    int32_t shader;
    bool indexed, packed;
} PectinVertexRequest;

typedef struct {
    size_t count;
    PectinGeometry geometry;
    PectinMetalSources sources;
    bool texture_matrix[2], wide, valid;
} PectinVertexInputs;

typedef struct {
    PectinVertexBuffer buffer;
    uint32_t stride;
    uint16_t offset;
    uint8_t format;
    bool per_vertex;
} PectinVertexAttribute;

typedef struct {
    const uint8_t *indices;
    size_t start, count, primitive;
    int64_t base;
    PectinVertexBuffer records;
    PectinGeometry geometry;
    PectinVertexAttribute attributes[4];
    bool wide, tint;
} PectinVertexDraw;

typedef struct {
    float matrix[16], texture[8];
    double viewport[4];
} PectinVertexTransform;

typedef struct {
    size_t primitives;
    float maximum;
} PectinVertexBatch;

_Static_assert(sizeof(PectinVertexBuffer) == 16 && _Alignof(PectinVertexBuffer) == 8 &&
               offsetof(PectinVertexBuffer, base) == 0 && offsetof(PectinVertexBuffer, length) == 8,
               "Metal vertex buffer");
_Static_assert(sizeof(PectinVertexRequest) == 32 && _Alignof(PectinVertexRequest) == 8 &&
               offsetof(PectinVertexRequest, count) == 0 && offsetof(PectinVertexRequest, index_bytes) == 8 &&
               offsetof(PectinVertexRequest, index_type) == 16 && offsetof(PectinVertexRequest, shader) == 24 &&
               offsetof(PectinVertexRequest, indexed) == 28 && offsetof(PectinVertexRequest, packed) == 29,
               "Metal vertex request");
_Static_assert(sizeof(PectinVertexInputs) == 40 && _Alignof(PectinVertexInputs) == 8 &&
               offsetof(PectinVertexInputs, count) == 0 && offsetof(PectinVertexInputs, geometry) == 8 &&
               offsetof(PectinVertexInputs, sources) == 24 && offsetof(PectinVertexInputs, texture_matrix) == 29 &&
               offsetof(PectinVertexInputs, wide) == 31 && offsetof(PectinVertexInputs, valid) == 32,
               "Metal vertex inputs");
_Static_assert(sizeof(PectinVertexAttribute) == 24 && _Alignof(PectinVertexAttribute) == 8 &&
               offsetof(PectinVertexAttribute, buffer) == 0 && offsetof(PectinVertexAttribute, stride) == 16 &&
               offsetof(PectinVertexAttribute, offset) == 20 && offsetof(PectinVertexAttribute, format) == 22 &&
               offsetof(PectinVertexAttribute, per_vertex) == 23, "Metal vertex attribute");
_Static_assert(sizeof(PectinVertexDraw) == 176 && _Alignof(PectinVertexDraw) == 8 &&
               offsetof(PectinVertexDraw, indices) == 0 && offsetof(PectinVertexDraw, start) == 8 &&
               offsetof(PectinVertexDraw, count) == 16 && offsetof(PectinVertexDraw, primitive) == 24 &&
               offsetof(PectinVertexDraw, base) == 32 && offsetof(PectinVertexDraw, records) == 40 &&
               offsetof(PectinVertexDraw, geometry) == 56 && offsetof(PectinVertexDraw, attributes) == 72 &&
               offsetof(PectinVertexDraw, wide) == 168 && offsetof(PectinVertexDraw, tint) == 169,
               "Metal vertex draw");
_Static_assert(sizeof(PectinVertexTransform) == 128 && _Alignof(PectinVertexTransform) == 8 &&
               offsetof(PectinVertexTransform, matrix) == 0 && offsetof(PectinVertexTransform, texture) == 64 &&
               offsetof(PectinVertexTransform, viewport) == 96, "Metal vertex transforms");
_Static_assert(sizeof(PectinVertexBatch) == 16 && _Alignof(PectinVertexBatch) == 8 &&
               offsetof(PectinVertexBatch, primitives) == 0 && offsetof(PectinVertexBatch, maximum) == 8,
               "Metal vertex batch");

// Lend the pipeline arrays and active fields in the first three configuration
// bytes. Check valid before looking up generic records in slot 1.
PectinVertexInputs pectin_metal_vertex_inputs(PectinVertexRequest, const uint8_t formats[8],
                                             const uint8_t buffers[8], PectinVertexBuffer config);

// Fill the optional viewport in an exclusive zeroed transform. Lend the
// complete MVP (64 bytes) and active texture matrix (16 or 32 bytes).
// Both inputs may alias. An unusable MVP returns false before texture reads.
bool pectin_metal_vertex_transform(PectinVertexBuffer mvp, PectinVertexBuffer texture, bool first, bool second,
                                   size_t width, size_t height, PectinVertexTransform *out);

// Use the input plan's count, capped at 65536 and clipped to the index range
// (count 16-bit entries, or 32-bit when wide). Only the active complete
// attribute or record fields need to be initialized. Lend separate outputs
// for count vertices and validity bytes. A rejected slot gets UV0 only.
PectinVertexBatch pectin_metal_project(const PectinVertexDraw *, const PectinVertexTransform *,
                                       struct RvVert *, uint8_t *);

// Reuse the same live inputs and projected arrays. Valid points additionally
// lend the diameter field in their record. Supply disjoint storage for six
// vertices per primitive. Only the returned vertex prefix is initialized.
size_t pectin_metal_expand(const PectinVertexDraw *, const struct RvVert *, const uint8_t *, struct RvVert *);
