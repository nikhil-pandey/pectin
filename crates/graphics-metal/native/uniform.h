#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    bool active, arguments, glass, image, blend, texture, matrix3, sdf;
} PectinUniformFields;

typedef struct {
    float width, height, radius;
    bool present, valid;
} PectinUniformGlass;

typedef struct {
    float image[2], blend[2], sdf;
    bool image_valid, blend_valid, texture_valid, matrix_available;
} PectinUniformColors;

_Static_assert(sizeof(PectinUniformFields) == 8 && _Alignof(PectinUniformFields) == 1 &&
               offsetof(PectinUniformFields, active) == 0 && offsetof(PectinUniformFields, arguments) == 1 &&
               offsetof(PectinUniformFields, glass) == 2 && offsetof(PectinUniformFields, image) == 3 &&
               offsetof(PectinUniformFields, blend) == 4 && offsetof(PectinUniformFields, texture) == 5 &&
               offsetof(PectinUniformFields, matrix3) == 6 && offsetof(PectinUniformFields, sdf) == 7,
               "Metal active fragment uniforms");
_Static_assert(sizeof(PectinUniformGlass) == 16 && _Alignof(PectinUniformGlass) == 4 &&
               offsetof(PectinUniformGlass, width) == 0 && offsetof(PectinUniformGlass, height) == 4 &&
               offsetof(PectinUniformGlass, radius) == 8 && offsetof(PectinUniformGlass, present) == 12 &&
               offsetof(PectinUniformGlass, valid) == 13, "Metal glass extents");
_Static_assert(sizeof(PectinUniformColors) == 24 && _Alignof(PectinUniformColors) == 4 &&
               offsetof(PectinUniformColors, image) == 0 && offsetof(PectinUniformColors, blend) == 8 &&
               offsetof(PectinUniformColors, sdf) == 16 && offsetof(PectinUniformColors, image_valid) == 20 &&
               offsetof(PectinUniformColors, blend_valid) == 21 && offsetof(PectinUniformColors, texture_valid) == 22 &&
               offsetof(PectinUniformColors, matrix_available) == 23, "Metal fragment color parameters");

PectinUniformFields pectin_metal_uniform_fields(int32_t fragment, int32_t operation, int32_t first,
                                               int32_t second, int32_t texture, int32_t blend, int32_t tint);

// Return the selected fields unchanged. Supply NULL or a live, immutable
// binding with the initialized active fields below. All raster outputs
// are separate, exclusive and zeroed by the encoder. No pointer escapes.
//
// Arguments read the complete floats in the first 96 bytes. A glass
// record of at least 48 bytes supplies floats 0, 1 and 10.
PectinUniformGlass pectin_metal_uniform_stages(PectinUniformFields, const uint8_t *, size_t, float (*)[2][12]);

// Inline bindings of at least 384 bytes use floats. Other bindings use
// halves. Active complete fields start at 96 for the 22 blend values or
// SDF width and 272 (float) or 208 (half) for the 22 image values and 12
// texture coefficients. The half texture layout also supplies 20 or 28
// consecutive halves at 208 when 248 or 264 bytes are present.
PectinUniformColors pectin_metal_uniform_colors(PectinUniformFields, const uint8_t *, size_t, bool,
                                               float (*)[20], float (*)[20], float (*)[12], float (*)[28]);
