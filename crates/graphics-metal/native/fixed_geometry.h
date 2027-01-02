#pragma once
#include "fixed_draw.h"

typedef struct {
    float x, y, width, height;
    float u0, v0, u1, v1;
    float r, g, b, a;
} PectinQuad;

typedef struct {
    const void *data;
    size_t bytes, offset;
} PectinSpan;

typedef enum { PECTIN_STAGED, PECTIN_NO_SPACE, PECTIN_INVALID_MESH } PectinStage;

// Compact application vertex stream and vertex constants. Matrix storage
// is column-major. Depth uses the canvas width, independent of color pitch.
typedef struct {
    float x, y, z, nx, ny, nz;
    float r, g, b, a;
} PectinVertex;

typedef struct {
    float mvp[16], lightDir[4];
} PectinLighting;
_Static_assert(sizeof(PectinVertex) == 40 && sizeof(PectinLighting) == 80, "Vertex inputs");

// The app selects the vertex stride with the size of its uniform block.
// Metal permits byte offsets, so copy the compact form before reading it.
typedef struct {
    PectinMeshUniforms constants;
    bool has_uv;
} PectinMeshInput;

_Static_assert(sizeof(PectinMeshInput) == 180 && _Alignof(PectinMeshInput) == 4 &&
               offsetof(PectinMeshInput, constants) == 0 && offsetof(PectinMeshInput, has_uv) == 176 &&
               offsetof(PectinMeshUniforms, mvp) == 0 && offsetof(PectinMeshUniforms, model) == 64 &&
               offsetof(PectinMeshUniforms, lightDir) == 128 && offsetof(PectinMeshUniforms, camPos) == 144 &&
               offsetof(PectinLighting, mvp) == 0 && offsetof(PectinLighting, lightDir) == 64, "Mesh inputs");
_Static_assert(PECTIN_MESH_LIT == 6 && PECTIN_MESH_TEXTURE == 7, "Fixed mesh programs");
_Static_assert(sizeof(((PectinRenderPass *)0)->dependencies) == 28 * sizeof(uint32_t),
               "Fixed pass dependencies");
_Static_assert(sizeof(PectinQuad) == 48 && _Alignof(PectinQuad) == 4 &&
               offsetof(PectinQuad, x) == 0 && offsetof(PectinQuad, y) == 4 &&
               offsetof(PectinQuad, width) == 8 && offsetof(PectinQuad, height) == 12 &&
               offsetof(PectinQuad, u0) == 16 && offsetof(PectinQuad, v0) == 20 &&
               offsetof(PectinQuad, u1) == 24 && offsetof(PectinQuad, v1) == 28 &&
               offsetof(PectinQuad, r) == 32 && offsetof(PectinQuad, g) == 36 &&
               offsetof(PectinQuad, b) == 40 && offsetof(PectinQuad, a) == 44, "Fixed quad");
_Static_assert(offsetof(PectinQuadVertex, y) == 4 && offsetof(PectinQuadVertex, v) == 12 &&
               offsetof(PectinQuadVertex, g) == 20 && offsetof(PectinQuadVertex, b) == 24 &&
               offsetof(PectinQuadVertex, a) == 28 && offsetof(PectinMeshVertex, v) == 44,
               "Fixed vertex components");
_Static_assert(sizeof(PectinSpan) == 24 && _Alignof(PectinSpan) == 8 && offsetof(PectinSpan, data) == 0 &&
               offsetof(PectinSpan, bytes) == 8 && offsetof(PectinSpan, offset) == 16, "Fixed mesh binding");
_Static_assert(sizeof(PectinStage) == 4 && PECTIN_STAGED == 0 && PECTIN_NO_SPACE == 1 &&
               PECTIN_INVALID_MESH == 2, "Mesh staging result");

PectinMeshInput pectin_mesh_input(const void *source, size_t length);
void pectin_reference(PectinRenderer *, uint32_t handle);
bool pectin_draw_quad(PectinRenderer *, int pipe, PectinQuad, PectinBindings, uint32_t handle, int blend);
PectinStage pectin_stage_mesh(PectinRenderer *, PectinSpan vertices, bool with_uv,
                              size_t first, size_t count, PectinSpan indices,
                              unsigned index_width, uint32_t *address);
void pectin_draw_mesh(PectinRenderer *, uint32_t address, uint32_t first, uint32_t count,
                      const PectinMeshUniforms *, uint32_t texture, uint32_t handle, bool cull);
