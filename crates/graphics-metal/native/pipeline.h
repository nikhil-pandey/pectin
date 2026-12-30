#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    int32_t level;
    bool changed, cancel;
} PectinMetalAirMode;

_Static_assert(sizeof(PectinMetalAirMode) == 8 && _Alignof(PectinMetalAirMode) == 4 &&
               offsetof(PectinMetalAirMode, level) == 0 && offsetof(PectinMetalAirMode, changed) == 4 &&
               offsetof(PectinMetalAirMode, cancel) == 5, "Metal AIR mode");

typedef enum : uint8_t {
    PectinComputeAir, PectinComputeTryQuartzCore, PectinComputeBuiltin, PectinComputeRequireBuiltin,
} PectinMetalComputeRoute;

typedef enum : uint8_t {
    PectinRenderBuiltin, PectinRenderAir, PectinRenderRefuseMesh,
} PectinMetalRenderRoute;

typedef struct {
    size_t patch, views;
    bool primary, primary_air, fragment, fragment_air, dynamic_libraries, linked;
} PectinMetalRequirements;

typedef enum : uint8_t {
    PectinPipelineAccepted, PectinPipelineMissingAir, PectinPipelineTriangle, PectinPipelineQuad,
    PectinPipelineOtherPatch, PectinPipelineAmplification, PectinPipelineLibraries, PectinPipelineLinked,
} PectinMetalPipelineRefusal;

typedef enum : uint8_t {
    PectinLinkAccept, PectinLinkMissingAir, PectinLinkFull,
} PectinMetalLink;

typedef struct {
    float coverage;
    uint8_t mask, logic;
} PectinMetalOpenGL;

typedef struct {
    uint8_t compare;
    bool write, stencil;
    uint8_t faces[2][6];
} PectinMetalDepthStencil;

typedef struct {
    uint64_t mask;
    uint32_t size;
    uint8_t word, copy_bytes, raw_bytes;
} PectinMetalConstant;

_Static_assert(sizeof(PectinMetalDepthStencil) == 15 && _Alignof(PectinMetalDepthStencil) == 1 &&
               offsetof(PectinMetalDepthStencil, compare) == 0 && offsetof(PectinMetalDepthStencil, write) == 1 &&
               offsetof(PectinMetalDepthStencil, stencil) == 2 && offsetof(PectinMetalDepthStencil, faces) == 3,
               "Metal depth and stencil state");
_Static_assert(sizeof(PectinMetalConstant) == 16 && _Alignof(PectinMetalConstant) == 8 &&
               offsetof(PectinMetalConstant, mask) == 0 && offsetof(PectinMetalConstant, size) == 8 &&
               offsetof(PectinMetalConstant, word) == 12 && offsetof(PectinMetalConstant, copy_bytes) == 13 &&
               offsetof(PectinMetalConstant, raw_bytes) == 14, "Metal constant storage");
_Static_assert(sizeof(PectinMetalComputeRoute) == 1 && sizeof(PectinMetalRenderRoute) == 1 &&
               sizeof(PectinMetalPipelineRefusal) == 1 && sizeof(PectinMetalLink) == 1, "Metal pipeline codes");
_Static_assert(sizeof(PectinMetalRequirements) == 24 && _Alignof(PectinMetalRequirements) == 8 &&
               offsetof(PectinMetalRequirements, patch) == 0 && offsetof(PectinMetalRequirements, views) == 8 &&
               offsetof(PectinMetalRequirements, primary) == 16 && offsetof(PectinMetalRequirements, primary_air) == 17 &&
               offsetof(PectinMetalRequirements, fragment) == 18 && offsetof(PectinMetalRequirements, fragment_air) == 19 &&
               offsetof(PectinMetalRequirements, dynamic_libraries) == 20 && offsetof(PectinMetalRequirements, linked) == 21,
               "Metal pipeline requirements");
_Static_assert(sizeof(PectinMetalOpenGL) == 8 && _Alignof(PectinMetalOpenGL) == 4 &&
               offsetof(PectinMetalOpenGL, coverage) == 0 && offsetof(PectinMetalOpenGL, mask) == 4 &&
               offsetof(PectinMetalOpenGL, logic) == 5, "Metal OpenGL state");

int32_t pectin_metal_air_request(int32_t environment, bool opt_in);
PectinMetalAirMode pectin_metal_air_mode(int32_t requested, bool limited, bool disabled, int32_t previous);
bool pectin_metal_require_archive(bool window_server, size_t options);
PectinMetalComputeRoute pectin_metal_compute_route(bool window_server, bool function, bool builtin);
PectinMetalRenderRoute pectin_metal_render_route(bool window_server, bool mesh, bool vertex_air, bool fragment_air);
PectinMetalPipelineRefusal pectin_metal_pipeline_check(PectinMetalRequirements requirements);
PectinMetalLink pectin_metal_link_function(bool named, size_t length, uint32_t used, uint32_t capacity);
PectinMetalOpenGL pectin_metal_opengl(bool enabled, size_t logic, size_t mask, float coverage, bool invert);
uint32_t pectin_metal_vertex_stride(size_t stride);
uint8_t pectin_metal_vertex_format(size_t format, bool builtin, size_t buffer);
extern const PectinMetalDepthStencil pectin_metal_draw_defaults;
PectinMetalDepthStencil pectin_metal_depth_stencil(PectinMetalDepthStencil input, bool descriptor, uint8_t faces);
PectinMetalConstant pectin_metal_constant(size_t data_type, int32_t index);
