#pragma once
#include <stdbool.h>
#include "mfcs.h"

struct pectin_texture_view {
   uint32_t handle, width, height, kind, layers, levels;
};

_Static_assert(MFCS_MAX_TEXTURES == 16 && MFCS_MAX_BUFFERS == 31 && MFCS_MAX_LEVELS == 15 &&
               MFCS_TEX_2D == 0, "compute texture limits");
_Static_assert(sizeof(struct pectin_texture_view) == 24 && _Alignof(struct pectin_texture_view) == 4 &&
               offsetof(struct pectin_texture_view, handle) == 0 && offsetof(struct pectin_texture_view, width) == 4 &&
               offsetof(struct pectin_texture_view, height) == 8 && offsetof(struct pectin_texture_view, kind) == 12 &&
               offsetof(struct pectin_texture_view, layers) == 16 && offsetof(struct pectin_texture_view, levels) == 20,
               "pectin_texture_view");

bool pectin_raster_reads(struct pectin_texture_view, const uint32_t *groups,
                         const uint32_t *local, const uint32_t *threads);

static inline struct pectin_texture_view
texture_view(const struct mfcs_texture *src)
{
   return (struct pectin_texture_view){src->handle, src->width, src->height, src->kind, src->layers, src->levels};
}

static inline bool
prefer_raster_reads(const struct mfcs_texture *src, const uint32_t groups[3],
                    const uint32_t local[3], const uint32_t *threads)
{
   return pectin_raster_reads(texture_view(src), groups, local, threads);
}
