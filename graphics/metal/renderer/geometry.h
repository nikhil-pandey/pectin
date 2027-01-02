#pragma once
#include "../../../crates/graphics-metal/native/fixed_draw.h"

typedef struct {
    float x, y, width, height;
    float u0, v0, u1, v1;
    float r, g, b, a;
} PectinQuad;

typedef struct {
    const void *data;
    size_t bytes, offset;
} PectinSpan;

typedef enum { PECTIN_STAGED, PECTIN_NO_SPACE, PECTIN_INVALID_MESH } PectinStage;

#include "../../../crates/graphics-metal/native/fixed_geometry.h"
