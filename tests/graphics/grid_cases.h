#pragma once

#include <assert.h>

// The original fixed-function Metal checks also run in the portable job comparison.
static void test_supertile_grid(PectinGrid (*choose_grid)(uint32_t, uint32_t, uint32_t)) {
    for (unsigned x = 1; x <= 256; x++) {
        for (unsigned y = 1; y <= 256; y++) {
            for (unsigned limit = 255; limit <= 256; limit++) {
                const PectinGrid grid = choose_grid(x, y, limit);
                assert(grid.columns <= 255 && grid.rows <= 255);
                assert(grid.columns * grid.rows <= limit);
                assert(grid.width * grid.columns >= x && grid.height * grid.rows >= y);
                assert((grid.columns - 1) * grid.width < x && (grid.rows - 1) * grid.height < y);
                assert(grid.height == grid.width || grid.height == grid.width + 1);
            }
        }
    }
    assert(choose_grid(16, 16, 256).rows == 16);
    assert(choose_grid(16, 16, 255).rows == 8);
}
