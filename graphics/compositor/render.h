/* Synchronous compositor recording. The renderer holds g_lock, owns the
 * native frame and keeps all client and job storage live. Callbacks must
 * never unwind or retain references to Rust arguments. */
#ifndef PECTIN_RENDER_H
#define PECTIN_RENDER_H
#include "drawing.h"

enum { PECTIN_BLUR_DONE, PECTIN_BLUR_ALLOC_FAILED, PECTIN_BLUR_COPY_FAILED };
struct pectin_render_ops {
   const struct pectin_texture_ops *textures;
   void (*select_target)(void *, bool track, bool blur, struct mfws_ref reads[2]);
   struct pectin_raster (*raster)(const struct mfws_draw *, uint32_t limit);
   struct pectin_pipeline (*settings)(const struct mfws_draw *, const struct stage_draw *, int hw, int sb);
   bool (*crop)(const struct mfws_draw *, struct blur_region *);
   uint64_t (*keys)(void *, uint32_t *blocks, bool *unbounded);
   const struct mf_render_pipeline *(*pipeline)(uint64_t key);
   struct pectin_draw_room (*room)(struct mf_bo *const **buffers, uint32_t bcl_bytes, uint32_t indirect_bytes);
   struct pectin_stream_buffers (*streams)(void);
   uint32_t (*emit)(void *, const struct pectin_raster *, const struct pectin_bound *,
                    const struct pectin_selected *, uint32_t bytes, uint64_t key, struct mf_rect *clip);
   uint32_t (*capacity)(void);
   uint32_t (*blur)(void *, const struct pectin_bound *, struct blur_region, struct pectin_blur_copy,
                    struct mf_surface **result);
   bool (*encode)(void *, const struct pectin_draw_plan *, const struct pectin_raster *, const struct pectin_bound *,
                  const struct pectin_draw_bindings *);
   void (*destroy)(void *);
   void (*trace)(void *, struct mf_rect clip, struct blur_region, bool tiled);
};

/* The draw and target are validated before entry. Room supplies the
 * initialized BO prefix. Emit consumes the selected slot's reservation.
 * The frame owns any tiled surface through the encode operation. */
struct pectin_binding_status pectin_render_draw(const struct pectin_render_ops *, void *frame,
   const struct mfws_draw *, const struct stage_draw *, struct pectin_target_key);

/* The outer clear runs unlocked. Its hardware attempt and fallback draw
 * each acquire and release g_lock. The inner clear runs under that lock
 * after switching to the target. Colors and vertices are borrowed. */
bool pectin_clear_surface(uint32_t conn, const struct mfws_surface *, struct pectin_clear,
   uint32_t width, uint32_t height,
   bool (*hardware)(uint32_t, const struct mfws_surface *, const struct pectin_color *),
   bool (*draw)(uint32_t, const struct mfws_surface *, const struct pectin_quad *));
bool pectin_hardware_clear(const struct pectin_order *, struct pectin_target_key, const struct mfws_surface *,
   const struct pectin_color *, void (*replace)(const struct pectin_color *),
   bool (*begin)(const struct mfws_surface *, const struct pectin_color *));

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_render_ops, field) == offset, "render " #field)
_Static_assert(sizeof(struct pectin_render_ops) == 120 && _Alignof(struct pectin_render_ops) == 8, "render operations");
CHECK_OP(textures, 0);
CHECK_OP(select_target, 8);
CHECK_OP(raster, 16);
CHECK_OP(settings, 24);
CHECK_OP(crop, 32);
CHECK_OP(keys, 40);
CHECK_OP(pipeline, 48);
CHECK_OP(room, 56);
CHECK_OP(streams, 64);
CHECK_OP(emit, 72);
CHECK_OP(capacity, 80);
CHECK_OP(blur, 88);
CHECK_OP(encode, 96);
CHECK_OP(destroy, 104);
CHECK_OP(trace, 112);
#undef CHECK_OP
#endif
