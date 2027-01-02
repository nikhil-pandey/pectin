#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// A sampler's ID is its state, so nothing has to keep a table of them. The clamps are in 1/256, V3D's precision.
typedef struct {
    uint8_t normalized, min_linear, mag_linear, mip, addr_s, addr_t, addr_r, border, compare, aniso;
    float lod_min, lod_max;
} PectinSampler;

_Static_assert(sizeof(PectinSampler) == 20 && _Alignof(PectinSampler) == 4 &&
               offsetof(PectinSampler, normalized) == 0 && offsetof(PectinSampler, min_linear) == 1 &&
               offsetof(PectinSampler, mag_linear) == 2 && offsetof(PectinSampler, mip) == 3 &&
               offsetof(PectinSampler, addr_s) == 4 && offsetof(PectinSampler, addr_t) == 5 &&
               offsetof(PectinSampler, addr_r) == 6 && offsetof(PectinSampler, border) == 7 &&
               offsetof(PectinSampler, compare) == 8 && offsetof(PectinSampler, aniso) == 9 &&
               offsetof(PectinSampler, lod_min) == 12 && offsetof(PectinSampler, lod_max) == 16,
               "Metal sampler");

struct mfcs_sampler;
uint64_t pectin_metal_sampler_id(PectinSampler sampler);
struct mfcs_sampler pectin_metal_bind_sampler(PectinSampler sampler, bool replace, float lo, float hi);
// Wait for mapped writes before lending the ID. A sampler output, if
// supplied, must be separate from the source and is cleared on a miss.
uint64_t pectin_metal_argument_resource(const uint8_t *bytes, size_t length, size_t binding, uint32_t field,
                                        struct mfcs_sampler *sampler);
