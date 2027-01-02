/* Locked pipeline cache and native shader builder. */
#ifndef PECTIN_PIPELINE_H
#define PECTIN_PIPELINE_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* Native storage of compiled pipelines is separate from this metadata. */
#define PECTIN_PIPELINE_SLOTS 1024
struct pectin_pipeline_slot {
   bool tried, ok;
   uint64_t key;
};

_Static_assert(sizeof(struct pectin_pipeline_slot) == 16 && _Alignof(struct pectin_pipeline_slot) == 8 &&
               offsetof(struct pectin_pipeline_slot, tried) == 0 && offsetof(struct pectin_pipeline_slot, ok) == 1 &&
               offsetof(struct pectin_pipeline_slot, key) == 8, "pipeline slot");

struct mf_render_pipeline;

/* The cache owns one native output per metadata slot under g_lock.
 * begin initializes a builder in Rust's stack slot. Each shader root
 * transfers separately to V3D, including on compilation failure.
 * The initializer never accesses the cache or program table.
 * Outputs stay live through GPU use. */
struct pectin_color_builder;
struct nir_shader;
struct pectin_pipelines {
   uint32_t (*programs)[31];
   struct pectin_pipeline_slot (*slots)[PECTIN_PIPELINE_SLOTS];
   struct mf_device *device;
   struct mf_render_pipeline *pipelines;
   struct pectin_color_builder (*begin)(void *storage, bool fragment, struct nir_shader **root);
};
_Static_assert(_Alignof(struct pectin_pipelines) == 8 &&
               offsetof(struct pectin_pipelines, programs) == 0 && offsetof(struct pectin_pipelines, slots) == 8 &&
               offsetof(struct pectin_pipelines, device) == 16 && offsetof(struct pectin_pipelines, pipelines) == 24 &&
               offsetof(struct pectin_pipelines, begin) == 32,
               "pipeline operations");
_Static_assert(sizeof(struct pectin_pipelines) == 40, "production pipeline operations");

#endif
