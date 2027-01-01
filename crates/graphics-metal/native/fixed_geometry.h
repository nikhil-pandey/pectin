#pragma once

// Included by graphics/metal/renderer/geometry.h. The fixed draw interface
// checks the shared stream, allocation and fixed vertex layouts.
typedef struct {
    size_t first, count;
    uint32_t index_width;
    bool with_uv;
} PectinFixedMesh;

typedef struct {
    uint32_t limit;
    bool valid, textured;
} PectinFixedMeshDraw;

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
_Static_assert(sizeof(PectinFixedMesh) == 24 && _Alignof(PectinFixedMesh) == 8 &&
               offsetof(PectinFixedMesh, first) == 0 && offsetof(PectinFixedMesh, count) == 8 &&
               offsetof(PectinFixedMesh, index_width) == 16 && offsetof(PectinFixedMesh, with_uv) == 20,
               "Fixed mesh request");
_Static_assert(sizeof(PectinFixedMeshDraw) == 8 && _Alignof(PectinFixedMeshDraw) == 4 &&
               offsetof(PectinFixedMeshDraw, limit) == 0 && offsetof(PectinFixedMeshDraw, valid) == 4 &&
               offsetof(PectinFixedMeshDraw, textured) == 5, "Fixed mesh draw");

// The renderer lends its initialized dependency list, exclusive stream cursor
// and writable vertex mapping for the call. Keep the source buffers readable
// and disjoint from the mapping. The address word is separate output storage.
uint32_t pectin_metal_fixed_reference(uint32_t (*)[28], uint32_t count, uint32_t handle);
PectinFixedAllocation pectin_metal_fixed_quad(PectinFixedStream *, uint8_t *cpu, PectinQuad,
                                              size_t width, size_t height);
PectinStage pectin_metal_fixed_stage(PectinFixedStream *, uint8_t *cpu, PectinFixedMesh,
                                      PectinSpan vertices, PectinSpan indices, uint32_t *address);
PectinFixedMeshDraw pectin_metal_fixed_mesh(uint32_t address, uint32_t first, uint32_t count, uint32_t texture);

static inline PectinFixedStream pectin_vertex_stream(const PectinRenderer *ctx) {
    return (PectinFixedStream){ctx->vertices.size, ctx->vertices.gpuVa, ctx->pass.vertex_bytes};
}

static inline void pectin_reference(PectinRenderer *ctx, uint32_t handle) {
    ctx->pass.dependency_count = pectin_metal_fixed_reference(
        &ctx->pass.dependencies, ctx->pass.dependency_count, handle);
}

#ifdef PECTIN_METAL_PASS_COMPARISON
// The fixed pipeline fixture fills its own six mesh vertices.
PectinFixedAllocation pectin_metal_fixed_vertices(PectinFixedStream *, size_t count, size_t stride);

static inline void *pectin_vertices(PectinRenderer *ctx, size_t count, size_t stride, uint32_t *gpu) {
    PectinFixedStream stream = pectin_vertex_stream(ctx);
    const PectinFixedAllocation block = pectin_metal_fixed_vertices(&stream, count, stride);
    ctx->pass.vertex_bytes = stream.used;
    if (!block.valid) return NULL;
    *gpu = block.address;
    return ctx->vertices.cpu + block.start;
}
#endif

static inline bool pectin_draw_quad(PectinRenderer *ctx, int pipe, PectinQuad q,
                                     PectinBindings bindings, uint32_t handle, int blend) {
    if (!ctx || !ctx->pass.active) return false;
    PectinFixedStream stream = pectin_vertex_stream(ctx);
    const PectinFixedAllocation block = pectin_metal_fixed_quad(
        &stream, ctx->vertices.cpu, q, ctx->pass.target.width, ctx->pass.target.height);
    ctx->pass.vertex_bytes = stream.used;
    if (!block.valid) return false;
    pectin_reference(ctx, handle);
    return pectin_draw(ctx, (PectinDraw){
        .pipe = pipe, .layout = &pectin_quad, .vertex = block.address, .count = 6, .limit = 6,
        .bindings = bindings, .blend = blend,
    });
}

static inline PectinStage pectin_stage_mesh(PectinRenderer *ctx, PectinSpan vertices, bool with_uv,
                                            size_t first, size_t count, PectinSpan indices,
                                            unsigned index_width, uint32_t *address) {
    PectinFixedStream stream = pectin_vertex_stream(ctx);
    const PectinFixedMesh mesh = {first, count, index_width, with_uv};
    const PectinStage result = pectin_metal_fixed_stage(&stream, ctx->vertices.cpu, mesh,
                                                       vertices, indices, address);
    ctx->pass.vertex_bytes = stream.used;
    return result;
}

static inline void pectin_draw_mesh(PectinRenderer *ctx, uint32_t address, uint32_t first,
                                     uint32_t count, const PectinMeshUniforms *params, uint32_t texture,
                                     uint32_t handle, bool cull) {
    const PectinFixedMeshDraw draw = pectin_metal_fixed_mesh(address, first, count, texture);
    if (!draw.valid) return;
    pectin_reference(ctx, handle);
    pectin_draw(ctx, (PectinDraw){
        .pipe = draw.textured ? PECTIN_MESH_TEXTURE : PECTIN_MESH_LIT, .layout = &pectin_mesh,
        .vertex = address, .first = first, .count = count, .limit = draw.limit,
        .bindings = { (const uint32_t *)params, { texture } },
        .cull = cull, .depth = true, .write_depth = true,
    });
}
