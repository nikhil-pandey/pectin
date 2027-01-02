/* Private projection of the active draw arguments used in shader selection. */
#ifndef PECTIN_PIPELINE_H
#define PECTIN_PIPELINE_H
#include "stage.h"

/* Native storage of compiled pipelines is separate from this metadata. */
#define PECTIN_PIPELINE_SLOTS 1024
struct pectin_pipeline_slot {
   bool tried, ok;
   uint64_t key;
};

_Static_assert(sizeof(struct pectin_pipeline_slot) == 16 && _Alignof(struct pectin_pipeline_slot) == 8 &&
               offsetof(struct pectin_pipeline_slot, tried) == 0 && offsetof(struct pectin_pipeline_slot, ok) == 1 &&
               offsetof(struct pectin_pipeline_slot, key) == 8, "pipeline slot");

struct pectin_pipelines;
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
   uint64_t (*now_us)(void);
};
_Static_assert(_Alignof(struct pectin_pipelines) == 8 &&
               offsetof(struct pectin_pipelines, programs) == 0 && offsetof(struct pectin_pipelines, slots) == 8 &&
               offsetof(struct pectin_pipelines, device) == 16 && offsetof(struct pectin_pipelines, pipelines) == 24 &&
               offsetof(struct pectin_pipelines, begin) == 32 && offsetof(struct pectin_pipelines, now_us) == 40,
               "pipeline operations");
_Static_assert(sizeof(struct pectin_pipelines) == 48, "production pipeline operations");

struct pectin_pipeline {
   int op;
   uint32_t inputs[2], formats[2], linear[2];
   int target;
   uint32_t hardware_blend, shader_blend, texture_fn;
   int taps;
   uint32_t divide_alpha, symmetry;
   float variable[4];
   uint32_t edge, trim;
   float copy[4];
   uint32_t size[2], glass_matrix;
   float glass_complement;
};

_Static_assert(sizeof(struct pectin_pipeline) == 112 && _Alignof(struct pectin_pipeline) == 4, "pipeline");
_Static_assert(offsetof(struct pectin_pipeline, op) == 0, "pipeline.op");
_Static_assert(offsetof(struct pectin_pipeline, inputs) == 4, "pipeline.inputs");
_Static_assert(offsetof(struct pectin_pipeline, formats) == 12, "pipeline.formats");
_Static_assert(offsetof(struct pectin_pipeline, linear) == 20, "pipeline.linear");
_Static_assert(offsetof(struct pectin_pipeline, target) == 28, "pipeline.target");
_Static_assert(offsetof(struct pectin_pipeline, hardware_blend) == 32, "pipeline.hardware_blend");
_Static_assert(offsetof(struct pectin_pipeline, shader_blend) == 36, "pipeline.shader_blend");
_Static_assert(offsetof(struct pectin_pipeline, texture_fn) == 40, "pipeline.texture_fn");
_Static_assert(offsetof(struct pectin_pipeline, taps) == 44, "pipeline.taps");
_Static_assert(offsetof(struct pectin_pipeline, divide_alpha) == 48, "pipeline.divide_alpha");
_Static_assert(offsetof(struct pectin_pipeline, symmetry) == 52, "pipeline.symmetry");
_Static_assert(offsetof(struct pectin_pipeline, variable) == 56, "pipeline.variable");
_Static_assert(offsetof(struct pectin_pipeline, edge) == 72, "pipeline.edge");
_Static_assert(offsetof(struct pectin_pipeline, trim) == 76, "pipeline.trim");
_Static_assert(offsetof(struct pectin_pipeline, copy) == 80, "pipeline.copy");
_Static_assert(offsetof(struct pectin_pipeline, size) == 96, "pipeline.size");
_Static_assert(offsetof(struct pectin_pipeline, glass_matrix) == 104, "pipeline.glass_matrix");
_Static_assert(offsetof(struct pectin_pipeline, glass_complement) == 108, "pipeline.glass_complement");

#endif
