#pragma once

// Included by graphics/metal/renderer/draw.h after the Mesa packet definitions.
extern const PectinVertexLayout pectin_quad, pectin_mesh;

typedef struct {
    uint32_t start, address;
    bool valid;
} PectinFixedAllocation;

typedef struct {
    uint64_t size;
    uint32_t base, used;
} PectinFixedStream;

typedef struct {
    PectinFixedAllocation record;
    uint32_t uniforms[3], attributes[4];
    uint8_t vectors[4];
} PectinFixedState;

typedef struct {
    uint16_t first, count;
} PectinFixedRange;

typedef struct {
    const PectinUniform *table;
    size_t entries, width, height;
    uint8_t *cpu;
    const uint32_t *constants;
    uint32_t storage[3];
} PectinFixedBindings;

typedef struct {
    size_t used;
    uint32_t capacity, pipeline, pipelines, count, index, index_width;
    int32_t blend;
    bool cull, depth, write_depth;
} PectinFixedDraw;

typedef struct {
    bool valid, reverse, write_depth;
    uint8_t compare;
    bool blend;
    uint8_t source_factor, index_type;
} PectinFixedPackets;

_Static_assert(sizeof(PectinQuadVertex) == 32 && offsetof(PectinQuadVertex, x) == 0 &&
               offsetof(PectinQuadVertex, u) == 8 && offsetof(PectinQuadVertex, r) == 16,
               "Quad attribute offsets");
_Static_assert(sizeof(PectinMeshVertex) == 48 && offsetof(PectinMeshVertex, px) == 0 &&
               offsetof(PectinMeshVertex, nx) == 12 && offsetof(PectinMeshVertex, r) == 24 &&
               offsetof(PectinMeshVertex, u) == 40, "Mesh attribute offsets");
_Static_assert(V3D71_GL_SHADER_STATE_RECORD_length == 32 && V3D71_GL_SHADER_STATE_ATTRIBUTE_RECORD_length == 16,
               "Fixed shader and attribute records");
_Static_assert(V3D_COMPARE_FUNC_LESS == 1 && V3D_COMPARE_FUNC_ALWAYS == 7 &&
               V3D_BLEND_FACTOR_ONE == 1 && V3D_BLEND_FACTOR_SRC_ALPHA == 6 &&
               INDEX_TYPE_16_BIT == 1 && INDEX_TYPE_32_BIT == 2, "Fixed draw packet fields");
_Static_assert(PECTIN_VIEWPORT_X_SCALE == 2 && PECTIN_VIEWPORT_Y_SCALE == 3 &&
               PECTIN_VIEWPORT_Z_OFFSET == 4 && PECTIN_VIEWPORT_Z_SCALE == 5 &&
               PECTIN_TMU_CONFIG_P0 == 6 && PECTIN_TMU_CONFIG_P1 == 7 && PECTIN_SSBO_OFFSET == 19 &&
               PECTIN_WORK_GROUP_BASE == 29 && PECTIN_INLINE_UBO == 37, "Fixed program binding IDs");

_Static_assert(sizeof(PectinVertexLayout) == 10 && _Alignof(PectinVertexLayout) == 1 &&
               offsetof(PectinVertexLayout, stride) == 0 && offsetof(PectinVertexLayout, count) == 1 &&
               offsetof(PectinVertexLayout, offset) == 2 && offsetof(PectinVertexLayout, components) == 6,
               "Fixed vertex layout");
_Static_assert(sizeof(PectinFixedAllocation) == 12 && _Alignof(PectinFixedAllocation) == 4 &&
               offsetof(PectinFixedAllocation, start) == 0 && offsetof(PectinFixedAllocation, address) == 4 &&
               offsetof(PectinFixedAllocation, valid) == 8, "Indirect allocation");
_Static_assert(sizeof(PectinFixedStream) == 16 && _Alignof(PectinFixedStream) == 8 &&
               offsetof(PectinFixedStream, size) == 0 && offsetof(PectinFixedStream, base) == 8 &&
               offsetof(PectinFixedStream, used) == 12, "Indirect stream");
_Static_assert(sizeof(PectinFixedState) == 44 && _Alignof(PectinFixedState) == 4 &&
               offsetof(PectinFixedState, record) == 0 && offsetof(PectinFixedState, uniforms) == 12 &&
               offsetof(PectinFixedState, attributes) == 24 && offsetof(PectinFixedState, vectors) == 40,
               "Fixed shader state");
_Static_assert(sizeof(PectinUniform) == 8 && _Alignof(PectinUniform) == 4 &&
               offsetof(PectinUniform, kind) == 0 && offsetof(PectinUniform, value) == 4, "Fixed uniform");
_Static_assert(sizeof(PectinFixedRange) == 4 && _Alignof(PectinFixedRange) == 2 &&
               offsetof(PectinFixedRange, first) == 0 && offsetof(PectinFixedRange, count) == 2,
               "Fixed uniform range");
_Static_assert(sizeof(PectinFixedBindings) == 64 && _Alignof(PectinFixedBindings) == 8 &&
               offsetof(PectinFixedBindings, table) == 0 && offsetof(PectinFixedBindings, entries) == 8 &&
               offsetof(PectinFixedBindings, width) == 16 && offsetof(PectinFixedBindings, height) == 24 &&
               offsetof(PectinFixedBindings, cpu) == 32 && offsetof(PectinFixedBindings, constants) == 40 &&
               offsetof(PectinFixedBindings, storage) == 48, "Fixed uniform bindings");
_Static_assert(sizeof(PectinFixedDraw) == 40 && _Alignof(PectinFixedDraw) == 8 &&
               offsetof(PectinFixedDraw, used) == 0 && offsetof(PectinFixedDraw, capacity) == 8 &&
               offsetof(PectinFixedDraw, pipeline) == 12 && offsetof(PectinFixedDraw, pipelines) == 16 &&
               offsetof(PectinFixedDraw, count) == 20 && offsetof(PectinFixedDraw, index) == 24 &&
               offsetof(PectinFixedDraw, index_width) == 28 && offsetof(PectinFixedDraw, blend) == 32 &&
               offsetof(PectinFixedDraw, cull) == 36 && offsetof(PectinFixedDraw, depth) == 37 &&
               offsetof(PectinFixedDraw, write_depth) == 38, "Fixed draw request");
_Static_assert(sizeof(PectinFixedPackets) == 7 && _Alignof(PectinFixedPackets) == 1 &&
               offsetof(PectinFixedPackets, valid) == 0 && offsetof(PectinFixedPackets, reverse) == 1 &&
               offsetof(PectinFixedPackets, write_depth) == 2 && offsetof(PectinFixedPackets, compare) == 3 &&
               offsetof(PectinFixedPackets, blend) == 4 && offsetof(PectinFixedPackets, source_factor) == 5 &&
               offsetof(PectinFixedPackets, index_type) == 6, "Fixed draw packets");

// Lend the exclusive stream cursor and mapping for each call. Keep the
// generated table, selected inline words and vertex layout readable until
// return. The program determines which words of non-null constants exist.
PectinFixedAllocation pectin_metal_fixed_indirect(PectinFixedStream *, uint32_t alignment, uint32_t bytes);
uint32_t pectin_metal_fixed_uniforms(PectinFixedStream *, PectinFixedBindings, PectinFixedRange);
PectinFixedState pectin_metal_fixed_state(PectinFixedStream *, PectinFixedBindings,
                                          const PectinFixedRange (*)[3], const PectinVertexLayout *, uint32_t vertex);
PectinFixedPackets pectin_metal_fixed_packets(PectinFixedDraw);

static inline PectinFixedStream pectin_fixed_stream(const PectinRenderer *ctx) {
    return (PectinFixedStream){ctx->indirect.size, ctx->indirect.gpuVa, ctx->pass.indirect_bytes};
}

static inline PectinFixedRange pectin_fixed_range(const PectinProgram *shader) {
    return (PectinFixedRange){shader->first_uniform, shader->uniform_count};
}

static inline PectinFixedBindings pectin_fixed_bindings(const PectinRenderer *ctx, const PectinBindings *bindings) {
    return (PectinFixedBindings){
        pectin_bindings, sizeof pectin_bindings / sizeof *pectin_bindings,
        ctx->pass.target.width, ctx->pass.target.height, ctx->indirect.cpu,
        bindings->constants, {bindings->storage[0], bindings->storage[1], bindings->storage[2]}
    };
}

static inline uint8_t *pectin_indirect(PectinRenderer *ctx, uint32_t alignment, uint32_t bytes, uint32_t *address) {
    PectinFixedStream stream = pectin_fixed_stream(ctx);
    const PectinFixedAllocation block = pectin_metal_fixed_indirect(&stream, alignment, bytes);
    ctx->pass.indirect_bytes = stream.used;
    if (!block.valid) return NULL;
    *address = block.address;
    return ctx->indirect.cpu + block.start;
}

static inline uint32_t pectin_uniforms(PectinRenderer *ctx, const PectinProgram *shader,
                                       const PectinBindings *bindings) {
    PectinFixedStream stream = pectin_fixed_stream(ctx);
    const uint32_t gpu = pectin_metal_fixed_uniforms(&stream, pectin_fixed_bindings(ctx, bindings),
                                                     pectin_fixed_range(shader));
    ctx->pass.indirect_bytes = stream.used;
    return gpu;
}

static inline void pectin_fixed_attributes(uint8_t *out, const PectinDraw *draw,
                                           const PectinPipeline *pipe, const PectinFixedState *plan) {
    for (unsigned i = 0; i < draw->layout->count; ++i) {
        const struct V3D71_GL_SHADER_STATE_ATTRIBUTE_RECORD attr = {
            .type = ATTRIBUTE_FLOAT,
            .vec_size = plan->vectors[i],
            .address = plan->attributes[i],
            .stride = draw->layout->stride,
            .maximum_index = draw->limit,
            .number_of_values_read_by_vertex_shader = pipe->vertex.vattr_sizes[i],
            .number_of_values_read_by_coordinate_shader = pipe->coordinate.vattr_sizes[i],
        };
        V3D71_GL_SHADER_STATE_ATTRIBUTE_RECORD_pack(NULL, out, &attr);
        out += V3D71_GL_SHADER_STATE_ATTRIBUTE_RECORD_length;
    }
}

static inline bool pectin_shader_state(PectinRenderer *, const PectinDraw *, uint32_t *);

static inline int pectin_draw(PectinRenderer *ctx, PectinDraw draw) {
    if (!ctx || !ctx->pass.active) return 0;
    PectinCommandStream *commands = &ctx->pass.binning;
    const PectinFixedPackets plan = pectin_metal_fixed_packets((PectinFixedDraw){
        (uintptr_t)commands->cur - (uintptr_t)commands->base, commands->cap,
        (uint32_t)draw.pipe, PECTIN_PIPELINE_COUNT, draw.count, draw.index, draw.index_width,
        draw.blend, draw.cull, draw.depth, draw.write_depth
    });
    uint32_t state;
    if (!plan.valid || !pectin_shader_state(ctx, &draw, &state)) return 0;
    PECTIN_PACKET(commands, CFG_BITS,
        .enable_forward_facing_primitive = true,
        .enable_reverse_facing_primitive = plan.reverse,
        .clockwise_primitives = true,
        .z_clipping_mode = V3D_Z_CLIP_MODE_ZERO_TO_ONE,
        .z_updates_enable = plan.write_depth,
        .depth_test_function = plan.compare,
        .blend_enable = plan.blend);
    PECTIN_PACKET(commands, BLEND_ENABLES, .mask = plan.blend);
    if (plan.blend) {
        PECTIN_PACKET(commands, BLEND_CFG,
            .render_target_mask = 1,
            .alpha_blend_mode = V3D_BLEND_MODE_ADD, .color_blend_mode = V3D_BLEND_MODE_ADD,
            .alpha_blend_dst_factor = V3D_BLEND_FACTOR_INV_SRC_ALPHA,
            .color_blend_dst_factor = V3D_BLEND_FACTOR_INV_SRC_ALPHA,
            .alpha_blend_src_factor = V3D_BLEND_FACTOR_ONE,
            .color_blend_src_factor = plan.source_factor);
    }
    PECTIN_PACKET(commands, GL_SHADER_STATE,
        .address = state, .number_of_attribute_arrays = draw.layout->count);
    if (plan.index_type) {
        PECTIN_PACKET(commands, INDEX_BUFFER_SETUP, .address = draw.index, .size = draw.index_bytes);
        PECTIN_PACKET(commands, INDEXED_PRIM_LIST,
            .mode = V3D_PRIM_TRIANGLES, .length = draw.count, .index_type = plan.index_type);
    } else {
        PECTIN_PACKET(commands, VERTEX_ARRAY_PRIMS,
            .mode = V3D_PRIM_TRIANGLES, .length = draw.count, .index_of_first_vertex = draw.first);
    }
    ctx->pass.draws++;
    return 1;
}
