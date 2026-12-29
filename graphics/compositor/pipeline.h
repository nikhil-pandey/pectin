/* Private projection of the active draw arguments used in shader selection. */
#ifndef PECTIN_PIPELINE_H
#define PECTIN_PIPELINE_H
#include "stage.h"

/* Native storage of compiled pipelines is separate from this metadata.
 * A full cache or failed compile returns PECTIN_PIPELINE_SLOTS. */
#define PECTIN_PIPELINE_SLOTS 1024
struct pectin_pipeline_slot {
   bool tried, ok;
   uint64_t key;
};

enum { PECTIN_PIPE_COLOR, PECTIN_PIPE_BLEND, PECTIN_PIPE_XR10, PECTIN_PIPE_XR10_2P, PECTIN_PIPE_ONEPASS };
struct pectin_compile_plan {
   uint8_t components[3];
   uint8_t target;
};

_Static_assert(sizeof(struct pectin_pipeline_slot) == 16 && _Alignof(struct pectin_pipeline_slot) == 8 &&
               offsetof(struct pectin_pipeline_slot, tried) == 0 && offsetof(struct pectin_pipeline_slot, ok) == 1 &&
               offsetof(struct pectin_pipeline_slot, key) == 8, "pipeline slot");
_Static_assert(sizeof(struct pectin_compile_plan) == 4 && _Alignof(struct pectin_compile_plan) == 1 &&
               offsetof(struct pectin_compile_plan, components) == 0 && offsetof(struct pectin_compile_plan, target) == 3,
               "compile plan");

struct pectin_pipelines;
struct mf_render_pipeline;
#ifdef PECTIN_COMPOSITOR_COMPARISON
typedef bool (*pectin_compile_fn)(uint32_t slot, uint64_t key, struct pectin_compile_plan plan);
uint32_t pectin_cached_pipeline(struct pectin_pipeline_slot slots[PECTIN_PIPELINE_SLOTS], uint64_t key,
                                pectin_compile_fn compile);
const struct mf_render_pipeline *pectin_pipeline_lookup(const struct pectin_pipelines *, uint64_t key);
#endif

/* The cache owns one native output per metadata slot under g_lock.
 * A stage lends its stack builder to the emitter synchronously and
 * transfers its shader root to V3D, including on compilation failure.
 * Only the fragment can inspect the program table. No callback reenters
 * the cache or accesses its metadata. Outputs stay live through GPU use. */
struct pectin_color_builder;
struct nir_shader;
typedef void (*pectin_vertex_emitter)(struct pectin_color_builder);
typedef void (*pectin_fragment_emitter)(struct pectin_color_builder, uint64_t key, const uint32_t programs[31]);
struct pectin_pipelines {
   uint32_t (*programs)[31];
   struct pectin_pipeline_slot (*slots)[PECTIN_PIPELINE_SLOTS];
   struct mf_device *device;
   struct mf_render_pipeline *pipelines;
   struct nir_shader *(*vertex)(pectin_vertex_emitter);
   struct nir_shader *(*fragment)(uint64_t key, pectin_fragment_emitter);
   uint64_t (*now_us)(void);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   void (*report)(uint64_t key, bool ok, uint64_t elapsed_us, uint32_t instructions);
#endif
};
_Static_assert(_Alignof(struct pectin_pipelines) == 8 &&
               offsetof(struct pectin_pipelines, programs) == 0 && offsetof(struct pectin_pipelines, slots) == 8 &&
               offsetof(struct pectin_pipelines, device) == 16 && offsetof(struct pectin_pipelines, pipelines) == 24 &&
               offsetof(struct pectin_pipelines, vertex) == 32 && offsetof(struct pectin_pipelines, fragment) == 40 &&
               offsetof(struct pectin_pipelines, now_us) == 48, "pipeline operations");
#ifdef PECTIN_COMPOSITOR_COMPARISON
_Static_assert(sizeof(struct pectin_pipelines) == 64 && offsetof(struct pectin_pipelines, report) == 56,
               "comparison log");
#else
_Static_assert(sizeof(struct pectin_pipelines) == 56, "production pipeline operations");
#endif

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

#ifdef PECTIN_COMPOSITOR_COMPARISON
struct pectin_key_texture {
   uint32_t program;
   float next_mix;
   bool clamp, texels;
};
_Static_assert(sizeof(struct pectin_key_texture) == 12 && _Alignof(struct pectin_key_texture) == 4 &&
               offsetof(struct pectin_key_texture, program) == 0 && offsetof(struct pectin_key_texture, next_mix) == 4 &&
               offsetof(struct pectin_key_texture, clamp) == 8 && offsetof(struct pectin_key_texture, texels) == 9,
               "pipeline texture");

uint64_t pectin_pipeline_key(struct pectin_pipeline settings);
bool pectin_copy_trim(int op, uint32_t edge, int format, bool (*off)(const char *));
bool pectin_video_texels(uint32_t width, uint32_t height, uint32_t chroma_width, uint32_t chroma_height,
                          uint32_t pitch, const float matrix[12], bool (*off)(const char *));
uint64_t pectin_texture_keys(uint32_t table[31], const struct stage_draw *, const void *draw,
                              struct pectin_key_texture (*texture)(const void *, uint32_t, int), uint32_t *blocks);

static inline struct pectin_pipeline
pipeline_settings(const struct mfws_draw *d, const struct stage_draw *n, int hw, int sb)
{
   struct pectin_pipeline p = {
      .op = n->op, .inputs = {n->in[0], n->in[1]}, .formats = {n->fmt[0], n->fmt[1]},
      .linear = {n->used[0] && d->tex[0].linear, n->used[1] && d->tex[1].linear},
      .target = d->dst.fmt, .hardware_blend = hw, .shader_blend = sb, .texture_fn = d->texfn,
   };
   switch (n->op) {
   case MFWS_OP_BLUR:
   case MFWS_OP_CS_BLUR:
      p.divide_alpha = !!d->blur_div_a;
      p.taps = d->blur_taps;
      if (n->op == MFWS_OP_BLUR) p.symmetry = d->blur_sym;
      break;
   case MFWS_OP_VBLUR:
      p.variable[0] = d->vb[2];
      for (int i = 0; i < 3; ++i) p.variable[i + 1] = d->vb[i + 9];
      break;
   case MFWS_OP_COPY_CLAMP:
   case MFWS_OP_CS_CAP_DS:
   case MFWS_OP_HDR_BACKDROP_QUARTER:
      p.edge = d->copy_edge;
      if (pectin_copy_trim(n->op, p.edge, n->fmt[0], mfws_off)) {
         p.trim = 1;
         for (int i = 0; i < 4; ++i) p.copy[i] = d->copy_rc[i];
         p.size[0] = d->tex[0].width;
         p.size[1] = d->tex[0].height;
      }
      break;
   case MFWS_OP_GLASS_TEX:
      p.glass_matrix = !!d->glass_cm_ok;
      if (p.glass_matrix) p.glass_complement = d->glass_mlc;
      break;
   }
   return p;
}

static inline uint64_t
pipeline_key(const struct mfws_draw *d, const struct stage_draw *n, int hw, int sb)
{
   return pectin_pipeline_key(pipeline_settings(d, n, hw, sb));
}

static inline struct pectin_key_texture
key_texture(const void *draw, uint32_t slot, int fmt)
{
   const struct mfws_draw *d = draw;
   const struct mfws_surface *s = &d->tex[slot];
   const uint32_t program = s->cparams && mfws_cprog_ok(s->cprog) ? s->cprog : 0;
   const bool texels = s->linear && mfws_fmt_ycc_planes(fmt) &&
      pectin_video_texels(s->width, s->height, s->c_width, s->c_height, s->pitch, s->ycc, mfws_off);
   return (struct pectin_key_texture){program, s->next_mix, program && s->cclamp, texels};
}

static inline uint64_t
texture_keys(uint32_t table[31], const struct mfws_draw *d, const struct stage_draw *n, uint32_t *blocks)
{
   return pectin_texture_keys(table, n, d, key_texture, blocks);
}
#endif
#endif
