#pragma once

#include <stdint.h>

// V3D 7.1 render-list coordinates are byte-sized. Search square and
// one-row-taller supertiles in increasing area, height first on ties.
typedef struct {
    uint32_t width, height;   // tiles in one supertile
    uint32_t columns, rows;   // supertiles in the frame
} PectinGrid;

PectinGrid pectin_grid(uint32_t x, uint32_t y, uint32_t budget);
