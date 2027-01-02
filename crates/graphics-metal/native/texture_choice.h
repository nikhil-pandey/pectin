#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "bitmap.h"

// QuartzCore binds its main color attachment to fragment slot 3. Other
// fragment slots compete by area with a bias for IOSurface-backed data.
// The 32x32 BGRA noise table is only excluded from fragment slots.
typedef enum {
    PECTIN_PRIMARY, PECTIN_FRAGMENT, PECTIN_REFERENCED, PECTIN_VERTEX
} PectinBindingKind;

typedef struct {
    void *chosen, *empty;
    size_t samples;
    uint64_t score;
    const char *label;
} PectinChoice;

_Static_assert(PECTIN_PRIMARY == 0 && PECTIN_FRAGMENT == 1 && PECTIN_REFERENCED == 2 && PECTIN_VERTEX == 3,
               "Metal desktop texture binding order");
_Static_assert(sizeof(PectinChoice) == 40 && _Alignof(PectinChoice) == 8 &&
               offsetof(PectinChoice, chosen) == 0 && offsetof(PectinChoice, empty) == 8 &&
               offsetof(PectinChoice, samples) == 16 && offsetof(PectinChoice, score) == 24 &&
               offsetof(PectinChoice, label) == 32, "Metal desktop texture choice");

// Keep the selected texels and optional coverage bytes readable until return.
size_t pectin_metal_sample_texture(PectinBitmap image, PectinCoverage alpha);
bool pectin_metal_layer_candidate(uint32_t kind, size_t width, size_t height, size_t format, bool surface);
// The caller exclusively lends the choice and retains every texture token.
bool pectin_metal_consider(PectinChoice *best, uint32_t kind, void *token, size_t samples, uint64_t area, bool surface);
