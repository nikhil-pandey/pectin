/* Synchronous compositor recording. The renderer holds g_lock, owns the
 * native frame and keeps all client and job storage live. Callbacks must
 * never unwind or retain references to Rust arguments. */
#ifndef PECTIN_RENDER_H
#define PECTIN_RENDER_H
#include "drawing.h"

/* Read the current slot again after waiting for producers. No device or
 * frame callback accesses the slot itself. The fixture supplies the UIF
 * surface, synchronous TFU command and base parameter block. */
struct draw_params;
struct pectin_param_input;
struct pectin_blur_ops {
   struct mf_device *device;
   struct mf_bo **(*slot)(void);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct mf_bo *(*create)(struct mf_device *, uint32_t size, const char *name, bool need_map);
   void (*destroy)(struct mf_device *, struct mf_bo *);
   struct mf_surface *(*prepare)(void *, const struct pectin_bound *, struct blur_region, uint32_t offset,
                                 struct mf_bo *, struct draw_params **);
   bool (*submit)(void *);
#endif
};

#ifndef PECTIN_COMPOSITOR_COMPARISON
struct pectin_blur_source;
/* stage_fields and destination_fields have already validated texture_fn
 * and format. All pointers are borrowed from the locked client draw. Unused
 * fields may be uninitialized, so project addresses before read tracking.
 * Only the blur crop filters vertices and uses native FP contraction. */
struct pectin_draw_fields {
   struct mfws_ref dst;
   const struct mfws_surface *textures[2];
   const struct mfws_vertex *const *vertices;
   const uint32_t *count;
   const float *offsets;
   const int *taps;
   const uint8_t *const *valid;
   float (*scale)(float, float, float);
   int format, texture_fn;
   const int *divide_alpha, *symmetry;
   const float *variable;
   const int *edge;
   const float *copy;
   const int *glass_matrix;
   const float *glass_complement;
   const int *unbounded;
};
_Static_assert(sizeof(struct pectin_draw_fields) == 144 && _Alignof(struct pectin_draw_fields) == 8,
               "draw inputs");
#define CHECK_READ(field, offset) _Static_assert(offsetof(struct pectin_draw_fields, field) == offset, #field)
CHECK_READ(dst, 0);
CHECK_READ(textures, 8);
CHECK_READ(vertices, 24);
CHECK_READ(count, 32);
CHECK_READ(offsets, 40);
CHECK_READ(taps, 48);
CHECK_READ(valid, 56);
CHECK_READ(scale, 64);
CHECK_READ(format, 72);
CHECK_READ(texture_fn, 76);
CHECK_READ(divide_alpha, 80);
CHECK_READ(symmetry, 88);
CHECK_READ(variable, 96);
CHECK_READ(edge, 104);
CHECK_READ(copy, 112);
CHECK_READ(glass_matrix, 120);
CHECK_READ(glass_complement, 128);
CHECK_READ(unbounded, 136);
#undef CHECK_READ
_Static_assert(sizeof(struct mfws_surface) >= 176 && _Alignof(struct mfws_surface) == 8, "texture prefix");
#define CHECK_SOURCE(field, offset) _Static_assert(offsetof(struct mfws_surface, field) == offset, #field)
CHECK_SOURCE(handle, 0);
CHECK_SOURCE(surface_id, 4);
CHECK_SOURCE(va, 8);
CHECK_SOURCE(bo_offset, 12);
CHECK_SOURCE(width, 16);
CHECK_SOURCE(height, 20);
CHECK_SOURCE(pitch, 24);
CHECK_SOURCE(normalized, 40);
CHECK_SOURCE(linear, 44);
CHECK_SOURCE(next_mix, 64);
CHECK_SOURCE(c_width, 96);
CHECK_SOURCE(c_height, 100);
CHECK_SOURCE(ycc, 104);
CHECK_SOURCE(cprog, 152);
CHECK_SOURCE(cparams, 160);
CHECK_SOURCE(cclamp, 168);
#undef CHECK_SOURCE

/* Keep the original client vertices through encoding. Only a successful
 * draw can write the scratch arrays of 512 and 256 rectangles. */
struct pectin_coverage_inputs {
   const struct mfws_vertex *vertices;
   const uint8_t *valid;
   struct mf_rect *touch, *full;
   bool strip;
};
_Static_assert(sizeof(struct pectin_coverage_inputs) == 40 && _Alignof(struct pectin_coverage_inputs) == 8,
               "coverage inputs");
#define CHECK_COVER(field, offset) _Static_assert(offsetof(struct pectin_coverage_inputs, field) == offset, #field)
CHECK_COVER(vertices, 0);
CHECK_COVER(valid, 8);
CHECK_COVER(touch, 16);
CHECK_COVER(full, 24);
CHECK_COVER(strip, 32);
#undef CHECK_COVER
#endif

struct pectin_render_ops {
   const struct pectin_texture_ops *textures;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   void (*select_target)(void *, bool track, bool blur, struct mfws_ref reads[2]);
   struct pectin_raster (*raster)(const struct mfws_draw *, uint32_t limit);
   struct pectin_pipeline (*settings)(const struct mfws_draw *, const struct stage_draw *, int hw, int sb);
   bool (*crop)(const struct mfws_draw *, struct blur_region *);
   uint64_t (*keys)(void *, uint32_t *blocks, bool *unbounded);
   const struct mf_render_pipeline *(*pipeline)(uint64_t key);
#else
   struct pectin_draw_fields (*fields)(const struct mfws_draw *);
   struct pectin_raster_fields (*raster)(const struct mfws_draw *);
   struct pectin_blur_source (*blur_source)(const struct mfws_draw *);
   const struct pectin_pipelines *pipelines;
#endif
   const struct pectin_draw_job *job;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   uint32_t (*emit)(void *, const struct pectin_raster *, const struct pectin_bound *,
                    const struct pectin_selected *, uint32_t bytes, uint64_t key, struct mf_rect *clip);
#else
   /* Project initialized scalars and opaque array addresses only after
    * a nonempty vertex emission. The frame retains all client inputs. */
   void (*parameters)(void *, const struct pectin_raster *, const struct pectin_bound *,
                      uint64_t key, struct pectin_param_input *);
#endif
   const struct pectin_blur_ops *blur;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool (*encode)(void *, const struct pectin_draw_plan *, const struct pectin_raster *, const struct pectin_bound *,
                  const struct pectin_draw_bindings *);
   void (*destroy)(void *);
   void (*trace)(void *, struct mf_rect clip, struct blur_region, bool tiled);
#else
   struct pectin_coverage_inputs (*coverage)(const struct mfws_draw *);
   void (*trace)(void *, struct mf_rect clip, struct blur_region, bool tiled, int reach);
#endif
};

/* The draw and target are validated before entry. The job supplies the
 * initialized BO prefix. Emit consumes the selected slot's reservation.
 * The frame owns any tiled surface through the encode operation. */
#ifdef PECTIN_COMPOSITOR_COMPARISON
struct pectin_binding_status pectin_render_draw(const struct pectin_render_ops *, void *frame,
   const struct mfws_draw *, const struct stage_draw *, struct pectin_target_key);
#endif

/* The outer clear runs unlocked. Its hardware attempt and fallback draw
 * each acquire and release g_lock. The inner clear runs under that lock
 * and switches targets before recording. Colors and vertices are borrowed. */
#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_clear_surface(uint32_t conn, const struct mfws_surface *, struct pectin_surface, struct pectin_color,
   bool (*hardware)(uint32_t, const struct mfws_surface *, const struct pectin_color *),
   bool (*draw)(uint32_t, const struct mfws_surface *, const struct pectin_quad *));
bool pectin_hardware_clear(const struct pectin_order *, struct pectin_target_key, const struct mfws_surface *,
   const struct pectin_color *, void (*replace)(const struct pectin_color *),
   bool (*begin)(const struct mfws_surface *, const struct pectin_color *));
#else
/* The frame points at uninitialized storage for a possible draw. Prepare
 * initializes it for one synchronous call, borrowing the six vertices. */
struct pectin_clear_ops {
   const struct pectin_draw_ops *draw;
   struct pectin_surface (*fields)(const struct mfws_surface *);
   struct pectin_target_key (*target)(const struct mfws_surface *);
   void (*replace)(const struct pectin_color *);
   void (*prepare)(struct mfws_draw *, const struct mfws_surface *, const struct pectin_quad *);
};
_Static_assert(sizeof(struct pectin_clear_ops) == 40 && _Alignof(struct pectin_clear_ops) == 8 &&
               offsetof(struct pectin_clear_ops, draw) == 0 && offsetof(struct pectin_clear_ops, fields) == 8 &&
               offsetof(struct pectin_clear_ops, target) == 16 && offsetof(struct pectin_clear_ops, replace) == 24 &&
               offsetof(struct pectin_clear_ops, prepare) == 32, "clear operations");
bool pectin_submit_clear(const struct pectin_clear_ops *, uint32_t conn, const struct mfws_surface *,
                         const float rgba[4], struct mfws_draw *, void *frame);
#endif

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_blur_ops, field) == offset, "blur " #field)
_Static_assert(_Alignof(struct pectin_blur_ops) == 8, "blur operations");
CHECK_OP(device, 0);
CHECK_OP(slot, 8);
#ifdef PECTIN_COMPOSITOR_COMPARISON
_Static_assert(sizeof(struct pectin_blur_ops) == 48, "scripted blur operations");
CHECK_OP(create, 16);
CHECK_OP(destroy, 24);
CHECK_OP(prepare, 32);
CHECK_OP(submit, 40);
#else
_Static_assert(sizeof(struct pectin_blur_ops) == 16, "blur operations");
#endif
#undef CHECK_OP

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_render_ops, field) == offset, "render " #field)
_Static_assert(_Alignof(struct pectin_render_ops) == 8, "render operations");
CHECK_OP(textures, 0);
CHECK_OP(raster, 16);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_OP(select_target, 8);
CHECK_OP(settings, 24);
CHECK_OP(crop, 32);
CHECK_OP(keys, 40);
CHECK_OP(pipeline, 48);
CHECK_OP(job, 56);
CHECK_OP(emit, 64);
CHECK_OP(blur, 72);
_Static_assert(sizeof(struct pectin_render_ops) == 104, "scripted render operations");
CHECK_OP(trace, 96);
CHECK_OP(encode, 80);
CHECK_OP(destroy, 88);
#else
CHECK_OP(fields, 8);
CHECK_OP(blur_source, 24);
CHECK_OP(pipelines, 32);
CHECK_OP(job, 40);
CHECK_OP(parameters, 48);
CHECK_OP(blur, 56);
CHECK_OP(coverage, 64);
CHECK_OP(trace, 72);
_Static_assert(sizeof(struct pectin_render_ops) == 80, "render operations");
#endif
#undef CHECK_OP
#endif
