/* Synchronous compositor recording. The renderer holds g_lock, owns the
 * draw frame and keeps all client and job storage live. Callbacks must
 * never unwind or retain references to Rust arguments. */
#ifndef PECTIN_RENDER_H
#define PECTIN_RENDER_H
#include "drawing.h"

/* Read the current slot again after waiting for producers. No device or
 * frame callback accesses the slot itself. The fixture supplies the UIF
 * surface, synchronous TFU command and base parameter block. */
struct draw_params;
struct pectin_blur_ops {
   struct mf_device *device;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct mf_bo **(*slot)(void);
   struct mf_bo *(*create)(struct mf_device *, uint32_t size, const char *name, bool need_map);
   void (*destroy)(struct mf_device *, struct mf_bo *);
   struct mf_surface *(*prepare)(void *, const struct pectin_bound *, struct blur_region, uint32_t offset,
                                 struct mf_bo *, struct draw_params **);
   bool (*submit)(void *);
#else
   const struct pectin_stream_storage *streams;
#endif
};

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
   /* Native contraction matches the vertex and crop expressions in geometry.h. */
   float (*scale)(float coordinate, float factor, float halo);
   const struct pectin_pipelines *pipelines;
#endif
   const struct pectin_draw_job *job;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   uint32_t (*emit)(void *, const struct pectin_raster *, const struct pectin_bound *,
                    const struct pectin_selected *, uint32_t bytes, uint64_t key, struct mf_rect *clip);
#endif
   const struct pectin_blur_ops *blur;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool (*encode)(void *, const struct pectin_draw_plan *, const struct pectin_raster *, const struct pectin_bound *,
                  const struct pectin_draw_bindings *);
   void (*destroy)(void *);
   void (*trace)(void *, struct mf_rect clip, struct blur_region, bool tiled);
#else
   /* The two initialized scratch arrays are exclusive under g_lock. */
   struct mf_rect (*touch)[512], (*full)[256];
   void (*trace)(const struct mfws_draw *, struct mf_rect clip, struct blur_region, bool tiled, int reach);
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
bool pectin_submit_clear(const struct pectin_draw_ops *, uint32_t conn, const struct mfws_surface *,
                         const float rgba[4]);
#endif

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_blur_ops, field) == offset, "blur " #field)
_Static_assert(_Alignof(struct pectin_blur_ops) == 8, "blur operations");
CHECK_OP(device, 0);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_OP(slot, 8);
_Static_assert(sizeof(struct pectin_blur_ops) == 48, "scripted blur operations");
CHECK_OP(create, 16);
CHECK_OP(destroy, 24);
CHECK_OP(prepare, 32);
CHECK_OP(submit, 40);
#else
CHECK_OP(streams, 8);
_Static_assert(sizeof(struct pectin_blur_ops) == 16, "blur operations");
#endif
#undef CHECK_OP

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_render_ops, field) == offset, "render " #field)
_Static_assert(_Alignof(struct pectin_render_ops) == 8, "render operations");
CHECK_OP(textures, 0);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_OP(select_target, 8);
CHECK_OP(raster, 16);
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
CHECK_OP(scale, 8);
CHECK_OP(pipelines, 16);
CHECK_OP(job, 24);
CHECK_OP(blur, 32);
CHECK_OP(touch, 40);
CHECK_OP(full, 48);
CHECK_OP(trace, 56);
_Static_assert(sizeof(struct pectin_render_ops) == 64, "render operations");
#endif
#undef CHECK_OP
#endif
