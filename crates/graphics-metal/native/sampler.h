#pragma once

// Included by graphics/metal/arguments.h after the native sampler value.
typedef struct {
    PectinSampler sampler;
    bool valid;
} PectinMetalDecodedSampler;

_Static_assert(sizeof(PectinSampler) == 20 && _Alignof(PectinSampler) == 4 &&
               offsetof(PectinSampler, normalized) == 0 && offsetof(PectinSampler, min_linear) == 1 &&
               offsetof(PectinSampler, mag_linear) == 2 && offsetof(PectinSampler, mip) == 3 &&
               offsetof(PectinSampler, addr_s) == 4 && offsetof(PectinSampler, addr_t) == 5 &&
               offsetof(PectinSampler, addr_r) == 6 && offsetof(PectinSampler, border) == 7 &&
               offsetof(PectinSampler, compare) == 8 && offsetof(PectinSampler, aniso) == 9 &&
               offsetof(PectinSampler, lod_min) == 12 && offsetof(PectinSampler, lod_max) == 16,
               "Metal sampler");
_Static_assert(sizeof(PectinMetalDecodedSampler) == 24 && _Alignof(PectinMetalDecodedSampler) == 4 &&
               offsetof(PectinMetalDecodedSampler, sampler) == 0 && offsetof(PectinMetalDecodedSampler, valid) == 20,
               "Metal sampler decoding");

uint64_t pectin_metal_sampler_id(PectinSampler sampler);
PectinMetalDecodedSampler pectin_metal_decode_sampler(uint64_t id);
