#pragma once
#include <stdbool.h>
#include "mfcs.h"

struct compute_fetches {
   uint32_t base, other;
};

struct pectin_texture_view {
   uint32_t handle, width, height, kind, layers, levels;
};

_Static_assert(MFCS_MAX_TEXTURES == 16 && MFCS_MAX_BUFFERS == 31 && MFCS_MAX_LEVELS == 15 &&
               MFCS_TEX_2D == 0, "compute texture limits");
_Static_assert(sizeof(struct compute_fetches) == 8 && _Alignof(struct compute_fetches) == 4 &&
               offsetof(struct compute_fetches, base) == 0 && offsetof(struct compute_fetches, other) == 4,
               "compute_fetches");
_Static_assert(sizeof(struct pectin_texture_view) == 24 && _Alignof(struct pectin_texture_view) == 4 &&
               offsetof(struct pectin_texture_view, handle) == 0 && offsetof(struct pectin_texture_view, width) == 4 &&
               offsetof(struct pectin_texture_view, height) == 8 && offsetof(struct pectin_texture_view, kind) == 12 &&
               offsetof(struct pectin_texture_view, layers) == 16 && offsetof(struct pectin_texture_view, levels) == 20,
               "pectin_texture_view");

bool pectin_raster_reads(struct pectin_texture_view, const uint32_t *groups,
                         const uint32_t *local, const uint32_t *threads);
struct compute_fetches pectin_record_fetch(struct compute_fetches, uint32_t slot, bool constant_zero);
bool pectin_base_copy(struct compute_fetches, uint32_t slot, struct pectin_texture_view,
                      const uint32_t *textures, const uint32_t *buffers);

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

static inline void
record_fetch(struct compute_fetches *uses, unsigned slot, bool constant_zero)
{
   *uses = pectin_record_fetch(*uses, slot, constant_zero);
}

static inline bool
base_copy_only(struct compute_fetches uses, unsigned slot, const struct mfcs_bindings *bind,
               uint32_t active_textures, uint32_t written_buffers)
{
   /* Pass only active binding handles across the ABI. */
   uint32_t textures[MFCS_MAX_TEXTURES] = {0}, buffers[MFCS_MAX_BUFFERS] = {0};
   for (unsigned i = 0; i < MFCS_MAX_TEXTURES; ++i)
      if (active_textures & (1u << i))
         textures[i] = bind->textures[i].handle;
   for (unsigned i = 0; i < MFCS_MAX_BUFFERS; ++i)
      if (written_buffers & (1u << i))
         buffers[i] = bind->buffers[i].handle;
   return pectin_base_copy(uses, slot, texture_view(&bind->textures[slot]), textures, buffers);
}
