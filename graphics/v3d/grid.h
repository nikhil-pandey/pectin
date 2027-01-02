#pragma once

#include <stdint.h>

// V3D 7.1 render-list coordinates are byte-sized. Search square and
// one-row-taller supertiles in increasing area, height first on ties.
typedef struct {
    uint32_t width, height;   // tiles in one supertile
    uint32_t columns, rows;   // supertiles in the frame
} PectinGrid;
