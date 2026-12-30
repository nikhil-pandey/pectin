#pragma once
#include "mfcs.h"
#include <stdbool.h>

struct pectin_tile_descriptor {
   const void *object;
   const void *(*attachments)(const void *);
   size_t (*format)(const void *, uint32_t);
};

struct pectin_pipeline_layout {
   size_t formats[MFRP_MAX_RTS];
   uint32_t mask, pixel_bytes, advertised;
};

struct pectin_tile_pass {
   uint32_t samples, layers, formats[MFRP_MAX_RTS];
   bool pipeline, color, depth, stencil;
};

struct pectin_tile_start {
   const char *error;
   uint32_t width, height;
   uint8_t count, resume[MFRP_MAX_RTS];
};

struct pectin_tile_dispatch {
   size_t threads[3];
   uint32_t width, height, tile_width, tile_height, attachments;
   bool match_tile;
};

struct pectin_tile_attachment {
   size_t level, image, format, expected;
   bool present;
};

struct pectin_tile_binding {
   uint8_t target, slot;
};

struct pectin_tile_plan {
   uint32_t groups[2], count;
   struct pectin_tile_binding bindings[MFRP_MAX_RTS];
};

struct pectin_tile_reason {
   char text[192];
};

_Static_assert(MFRP_MAX_RTS == 8 && MFCS_TILE_RT_SLOT(0) == 15 && MFCS_TILE_RT_SLOT(7) == 8,
               "tile render target bindings");
_Static_assert(sizeof(struct pectin_tile_descriptor) == 24 && _Alignof(struct pectin_tile_descriptor) == 8 &&
               offsetof(struct pectin_tile_descriptor, object) == 0 && offsetof(struct pectin_tile_descriptor, attachments) == 8 &&
               offsetof(struct pectin_tile_descriptor, format) == 16, "tile descriptor");
_Static_assert(sizeof(struct pectin_pipeline_layout) == 80 && _Alignof(struct pectin_pipeline_layout) == 8 &&
               offsetof(struct pectin_pipeline_layout, formats) == 0 && offsetof(struct pectin_pipeline_layout, mask) == 64 &&
               offsetof(struct pectin_pipeline_layout, pixel_bytes) == 68 &&
               offsetof(struct pectin_pipeline_layout, advertised) == 72, "compute and tile pipeline layout");
_Static_assert(sizeof(struct pectin_tile_pass) == 44 && _Alignof(struct pectin_tile_pass) == 4 &&
               offsetof(struct pectin_tile_pass, samples) == 0 && offsetof(struct pectin_tile_pass, layers) == 4 &&
               offsetof(struct pectin_tile_pass, formats) == 8 && offsetof(struct pectin_tile_pass, pipeline) == 40 &&
               offsetof(struct pectin_tile_pass, color) == 41 && offsetof(struct pectin_tile_pass, depth) == 42 &&
               offsetof(struct pectin_tile_pass, stencil) == 43, "tile pass");
_Static_assert(sizeof(struct pectin_tile_start) == 32 && _Alignof(struct pectin_tile_start) == 8 &&
               offsetof(struct pectin_tile_start, error) == 0 && offsetof(struct pectin_tile_start, width) == 8 &&
               offsetof(struct pectin_tile_start, height) == 12 && offsetof(struct pectin_tile_start, count) == 16 &&
               offsetof(struct pectin_tile_start, resume) == 17, "tile pass start");
_Static_assert(sizeof(struct pectin_tile_dispatch) == 48 && _Alignof(struct pectin_tile_dispatch) == 8 &&
               offsetof(struct pectin_tile_dispatch, threads) == 0 && offsetof(struct pectin_tile_dispatch, width) == 24 &&
               offsetof(struct pectin_tile_dispatch, height) == 28 && offsetof(struct pectin_tile_dispatch, tile_width) == 32 &&
               offsetof(struct pectin_tile_dispatch, tile_height) == 36 &&
               offsetof(struct pectin_tile_dispatch, attachments) == 40 &&
               offsetof(struct pectin_tile_dispatch, match_tile) == 44, "tile dispatch");
_Static_assert(sizeof(struct pectin_tile_attachment) == 40 && _Alignof(struct pectin_tile_attachment) == 8 &&
               offsetof(struct pectin_tile_attachment, level) == 0 && offsetof(struct pectin_tile_attachment, image) == 8 &&
               offsetof(struct pectin_tile_attachment, format) == 16 && offsetof(struct pectin_tile_attachment, expected) == 24 &&
               offsetof(struct pectin_tile_attachment, present) == 32, "tile attachment");
_Static_assert(sizeof(struct pectin_tile_binding) == 2 && _Alignof(struct pectin_tile_binding) == 1 &&
               offsetof(struct pectin_tile_binding, target) == 0 && offsetof(struct pectin_tile_binding, slot) == 1 &&
               sizeof(struct pectin_tile_plan) == 28 && _Alignof(struct pectin_tile_plan) == 4 &&
               offsetof(struct pectin_tile_plan, groups) == 0 && offsetof(struct pectin_tile_plan, count) == 8 &&
               offsetof(struct pectin_tile_plan, bindings) == 12, "tile plan");
_Static_assert(sizeof(struct pectin_tile_reason) == 192 && _Alignof(struct pectin_tile_reason) == 1 &&
               offsetof(struct pectin_tile_reason, text) == 0, "tile rejection");

/* Pass NULL for an encoder dimension query. The error string, if any, is static. */
struct pectin_tile_start pectin_cs_tile_start(uint32_t width, uint32_t height, const struct pectin_tile_pass *pass);

typedef struct pectin_tile_attachment (*pectin_tile_reader)(const void *, uint32_t);
struct pectin_cs_usage;

/* Query a compiled Metal pipeline before publication. A NULL descriptor
 * selects compute. Only the successful layout or the failure reason is written. */
bool mfcs_pipeline_layout(const struct mfcs_pipeline *, const struct pectin_tile_descriptor *,
                          struct pectin_pipeline_layout *, struct pectin_tile_reason *);
bool pectin_cs_pipeline_layout(const struct pectin_cs_usage *, uint32_t mask, uint32_t pixel_bytes,
                               const struct pectin_tile_descriptor *, struct pectin_pipeline_layout *,
                               struct pectin_tile_reason *);

/* Use only with a live pipeline. The attachment reader borrows the encoder's
 * arrays for this call. Success initializes the plan, failure the reason. */
bool mfcs_pipeline_tile_plan(const struct mfcs_pipeline *, struct pectin_tile_dispatch, const void *,
                             pectin_tile_reader, struct pectin_tile_plan *, struct pectin_tile_reason *);
bool pectin_cs_tile_plan(const struct pectin_cs_usage *, uint32_t mask, struct pectin_tile_dispatch,
                         const void *, pectin_tile_reader, struct pectin_tile_plan *, struct pectin_tile_reason *);
