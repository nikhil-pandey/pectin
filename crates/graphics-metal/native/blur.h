#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    int32_t taps, symmetry;
    bool divide_alpha, valid;
} PectinBlur;

typedef struct {
    float opacity, complement;
    bool valid;
} PectinGlassFace;

typedef struct {
    int32_t low, high;
} PectinAlphaColumns;

_Static_assert(sizeof(PectinBlur) == 12 && _Alignof(PectinBlur) == 4 &&
               offsetof(PectinBlur, taps) == 0 && offsetof(PectinBlur, symmetry) == 4 &&
               offsetof(PectinBlur, divide_alpha) == 8 && offsetof(PectinBlur, valid) == 9, "Metal blur taps");
_Static_assert(sizeof(PectinGlassFace) == 12 && _Alignof(PectinGlassFace) == 4 &&
               offsetof(PectinGlassFace, opacity) == 0 && offsetof(PectinGlassFace, complement) == 4 &&
               offsetof(PectinGlassFace, valid) == 8, "Metal glass face");
_Static_assert(sizeof(PectinAlphaColumns) == 8 && _Alignof(PectinAlphaColumns) == 4 &&
               offsetof(PectinAlphaColumns, low) == 0 && offsetof(PectinAlphaColumns, high) == 4, "Metal alpha columns");

// Lend immutable bindings with the active fields below initialized. Byte
// alignment suffices. Raster arrays are exclusive, separate and zeroed.
// No pointer escapes. Check the length for this kind before the native
// disable probe, then pass the same binding and kind to the decoder.
size_t pectin_metal_blur_bytes(int32_t kind, bool variable);
// Variable blur reads the first 13 floats. Regular blur reads the active
// float2 offsets at 0 and half weights at 64 per RV_BLUR_* in device.m.
// Only NARROW3 reads a half at 80. DS8 reads no weights.
bool pectin_metal_variable_blur(const uint8_t *, float (*)[14]);
PectinBlur pectin_metal_blur(int32_t kind, const uint8_t *, float (*)[16], float (*)[8]);

// NULL and short bindings are absent. EDR uses the first half. A glass
// binding of at least 184 bytes supplies 12 halves at 80 and one at 182.
// An extension of at least 20 bytes supplies a float at 16 independently
// of the face binding. Inputs may alias each other, never the output.
float pectin_metal_blur_edr(const uint8_t *, size_t);
PectinGlassFace pectin_metal_glass(const uint8_t *, size_t, const uint8_t *, size_t, float (*)[12]);

// Zero bytes rejects the dimensions. Otherwise lend a fresh float-aligned
// table of the returned size with the same dimensions. Source pixels in
// separate synchronized storage are initialized through the last complete
// pixel in each row. A NULL source supplies no pixels.
size_t pectin_metal_integral_bytes(int32_t width, int32_t height);
PectinAlphaColumns pectin_metal_integral(float *output, const uint8_t *source, size_t length, size_t pitch,
                                        size_t width, size_t height, bool half, bool trace);
