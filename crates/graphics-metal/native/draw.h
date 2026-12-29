#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint8_t vertex, fragment;
    bool matrix;
    uint8_t operation, inputs[2], glass_tint;
    bool plus_darker;
    uint8_t texture, blend;
    bool float_out, unbounded, ignore_color, blur_taps;
    uint8_t blur;
} PectinMetalClassification;

typedef struct {
    int32_t vertex, fragment, texture, input;
} PectinMetalShader;

typedef struct {
    bool try_air, legacy, skip, dynamic;
} PectinMetalRoute;

typedef enum : uint8_t {
    PectinAirDecline, PectinAirUse, PectinAirJoin,
} PectinMetalAir;

_Static_assert(sizeof(PectinMetalClassification) == 15 && _Alignof(PectinMetalClassification) == 1 &&
               offsetof(PectinMetalClassification, vertex) == 0 && offsetof(PectinMetalClassification, fragment) == 1 &&
               offsetof(PectinMetalClassification, matrix) == 2 && offsetof(PectinMetalClassification, operation) == 3 &&
               offsetof(PectinMetalClassification, inputs) == 4 && offsetof(PectinMetalClassification, glass_tint) == 6 &&
               offsetof(PectinMetalClassification, plus_darker) == 7 && offsetof(PectinMetalClassification, texture) == 8 &&
               offsetof(PectinMetalClassification, blend) == 9 && offsetof(PectinMetalClassification, float_out) == 10 &&
               offsetof(PectinMetalClassification, unbounded) == 11 && offsetof(PectinMetalClassification, ignore_color) == 12 &&
               offsetof(PectinMetalClassification, blur_taps) == 13 && offsetof(PectinMetalClassification, blur) == 14,
               "Metal shader classification");
_Static_assert(sizeof(PectinMetalShader) == 16 && _Alignof(PectinMetalShader) == 4 &&
               offsetof(PectinMetalShader, vertex) == 0 && offsetof(PectinMetalShader, fragment) == 4 &&
               offsetof(PectinMetalShader, texture) == 8 && offsetof(PectinMetalShader, input) == 12,
               "Metal draw shader");
_Static_assert(sizeof(PectinMetalRoute) == 4 && _Alignof(PectinMetalRoute) == 1 &&
               offsetof(PectinMetalRoute, try_air) == 0 && offsetof(PectinMetalRoute, legacy) == 1 &&
               offsetof(PectinMetalRoute, skip) == 2 && offsetof(PectinMetalRoute, dynamic) == 3 &&
               sizeof(PectinMetalAir) == 1, "Metal draw route");

// Borrow NUL-terminated shader names only until return. Only the application names may be null.
PectinMetalClassification pectin_metal_classify(const char *vertex, const char *fragment, bool descriptor,
                                               bool glass, bool bvcm, bool vcm_as_image);
bool pectin_metal_application_fragment(const char *vertex, const char *fragment);
// For a non-null configuration of at least 40 bytes, lend the count at
// byte 36 and the first byte of each active 16-byte record until return.
PectinMetalRoute pectin_metal_draw_route(PectinMetalShader shader, size_t primitive, bool forced, bool air, uint8_t mask,
                                        const uint8_t *config, size_t length);
PectinMetalAir pectin_metal_draw_air(PectinMetalShader shader, int32_t mode, bool prepared, bool required,
                                    bool same_pass, uint32_t draws);
