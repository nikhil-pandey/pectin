#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* The raster and binding records contain copied values only. The six
 * blend bytes are RGB source, destination, operation, then alpha in the
 * same order. Shader codes are signed to preserve unknown inputs. */
typedef struct {
    int32_t size[2];
    size_t pitch, length, pixel_bytes, format;
    double viewport[4];
    size_t scissor[4];
    int32_t blending;
    uint8_t state[6];
    bool has_scissor, glass_tint, unbounded;
} PectinWindowTarget;

typedef struct {
    int32_t size[2], clip[4], blending;
    uint8_t state[6];
    bool unbounded;
} PectinWindowInitialRaster;

_Static_assert(sizeof(PectinWindowTarget) == 120 && _Alignof(PectinWindowTarget) == 8 &&
               offsetof(PectinWindowTarget, size) == 0 && offsetof(PectinWindowTarget, pitch) == 8 &&
               offsetof(PectinWindowTarget, length) == 16 && offsetof(PectinWindowTarget, pixel_bytes) == 24 &&
               offsetof(PectinWindowTarget, format) == 32 && offsetof(PectinWindowTarget, viewport) == 40 &&
               offsetof(PectinWindowTarget, scissor) == 72 && offsetof(PectinWindowTarget, blending) == 104 &&
               offsetof(PectinWindowTarget, state) == 108 && offsetof(PectinWindowTarget, has_scissor) == 114 &&
               offsetof(PectinWindowTarget, glass_tint) == 115 && offsetof(PectinWindowTarget, unbounded) == 116,
               "WindowServer raster target");
_Static_assert(sizeof(PectinWindowInitialRaster) == 36 && _Alignof(PectinWindowInitialRaster) == 4 &&
               offsetof(PectinWindowInitialRaster, size) == 0 && offsetof(PectinWindowInitialRaster, clip) == 8 &&
               offsetof(PectinWindowInitialRaster, blending) == 24 && offsetof(PectinWindowInitialRaster, state) == 28 &&
               offsetof(PectinWindowInitialRaster, unbounded) == 34, "WindowServer initial raster");

PectinWindowInitialRaster pectin_metal_window_begin(PectinWindowTarget);

typedef struct {
    int32_t fragment, operation, input[2], texture, blend;
    uint8_t state[6];
    bool blending, plus_darker, unbounded;
} PectinWindowRaster;

typedef struct {
    uint8_t texture, blend, count, images[2];
    bool pipeline_blend, ignore_color;
} PectinWindowConfiguration;

typedef struct {
    PectinWindowRaster raster;
    bool ignore_color;
} PectinWindowGeneric;

_Static_assert(sizeof(PectinWindowConfiguration) == 7 && _Alignof(PectinWindowConfiguration) == 1 &&
               offsetof(PectinWindowConfiguration, texture) == 0 && offsetof(PectinWindowConfiguration, blend) == 1 &&
               offsetof(PectinWindowConfiguration, count) == 2 && offsetof(PectinWindowConfiguration, images) == 3 &&
               offsetof(PectinWindowConfiguration, pipeline_blend) == 5 &&
               offsetof(PectinWindowConfiguration, ignore_color) == 6, "WindowServer generic configuration");
_Static_assert(sizeof(PectinWindowGeneric) == 40 && _Alignof(PectinWindowGeneric) == 4 &&
               offsetof(PectinWindowGeneric, raster) == 0 && offsetof(PectinWindowGeneric, ignore_color) == 36,
               "WindowServer generic fragment");

PectinWindowGeneric pectin_metal_window_generic(PectinWindowRaster, PectinWindowConfiguration);

typedef struct {
    int32_t blend;
    bool destination, sdf, float_out, texture[2];
} PectinWindowReads;

typedef struct {
    int32_t size[2], table_size[2], taps;
    float weights[8], gain;
    bool has[2], program[2], alpha_only, table, uniform_weight, gain_valid;
    bool sdf, float_out, hdr;
    uint8_t mask;
} PectinWindowBindings;

typedef struct {
    uint32_t detail;
    float gain, weights[8];
    uint8_t reason, operation, input[2], texture, blend, mask;
    bool unbounded, used[2], raw_half[2];
} PectinWindowPlan;

_Static_assert(sizeof(PectinWindowRaster) == 36 && _Alignof(PectinWindowRaster) == 4 &&
               offsetof(PectinWindowRaster, fragment) == 0 && offsetof(PectinWindowRaster, operation) == 4 &&
               offsetof(PectinWindowRaster, input) == 8 && offsetof(PectinWindowRaster, texture) == 16 &&
               offsetof(PectinWindowRaster, blend) == 20 && offsetof(PectinWindowRaster, state) == 24 &&
               offsetof(PectinWindowRaster, blending) == 30 && offsetof(PectinWindowRaster, plus_darker) == 31 &&
               offsetof(PectinWindowRaster, unbounded) == 32,
               "WindowServer raster layout");
_Static_assert(sizeof(PectinWindowReads) == 12 && _Alignof(PectinWindowReads) == 4 &&
               offsetof(PectinWindowReads, blend) == 0 && offsetof(PectinWindowReads, destination) == 4 &&
               offsetof(PectinWindowReads, sdf) == 5 && offsetof(PectinWindowReads, float_out) == 6 &&
               offsetof(PectinWindowReads, texture) == 7,
               "WindowServer reads layout");
_Static_assert(sizeof(PectinWindowBindings) == 68 && _Alignof(PectinWindowBindings) == 4 &&
               offsetof(PectinWindowBindings, size) == 0 && offsetof(PectinWindowBindings, table_size) == 8 &&
               offsetof(PectinWindowBindings, taps) == 16 && offsetof(PectinWindowBindings, weights) == 20 &&
               offsetof(PectinWindowBindings, gain) == 52 && offsetof(PectinWindowBindings, has) == 56 &&
               offsetof(PectinWindowBindings, program) == 58 && offsetof(PectinWindowBindings, alpha_only) == 60 &&
               offsetof(PectinWindowBindings, table) == 61 && offsetof(PectinWindowBindings, uniform_weight) == 62 &&
               offsetof(PectinWindowBindings, gain_valid) == 63 && offsetof(PectinWindowBindings, sdf) == 64 &&
               offsetof(PectinWindowBindings, float_out) == 65 && offsetof(PectinWindowBindings, hdr) == 66 &&
               offsetof(PectinWindowBindings, mask) == 67,
               "WindowServer bindings layout");
_Static_assert(sizeof(PectinWindowPlan) == 52 && _Alignof(PectinWindowPlan) == 4 &&
               offsetof(PectinWindowPlan, detail) == 0 && offsetof(PectinWindowPlan, gain) == 4 &&
               offsetof(PectinWindowPlan, weights) == 8 && offsetof(PectinWindowPlan, reason) == 40 &&
               offsetof(PectinWindowPlan, operation) == 41 && offsetof(PectinWindowPlan, input) == 42 &&
               offsetof(PectinWindowPlan, texture) == 44 && offsetof(PectinWindowPlan, blend) == 45 &&
               offsetof(PectinWindowPlan, mask) == 46 && offsetof(PectinWindowPlan, unbounded) == 47 &&
               offsetof(PectinWindowPlan, used) == 48 && offsetof(PectinWindowPlan, raw_half) == 50,
               "WindowServer plan layout");

PectinWindowReads pectin_metal_window_reads(PectinWindowRaster, bool half_source, bool half_target,
                                             bool float_output, bool ignore_color);
PectinWindowPlan pectin_metal_window_plan(PectinWindowRaster, PectinWindowBindings, size_t primitive);

/* Lend count RvVert records and an optional byte mask until return. Only
 * x and y in each selected record must be initialized. */
uint64_t pectin_metal_window_area(const void *vertices, const uint8_t *valid, size_t count,
                                 int32_t x0, int32_t y0, int32_t x1, int32_t y1);

/* The compositor borrows six bytes. UINT32_MAX means unsupported. */
uint32_t pectin_ws_color_program(const uint8_t steps[6]);
