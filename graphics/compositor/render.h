/* Synchronous compositor recording. The renderer holds g_lock, owns the
 * draw frame and keeps all client and job storage live. Callbacks must
 * never unwind or retain references to Rust arguments. */
#ifndef PECTIN_RENDER_H
#define PECTIN_RENDER_H
#include "drawing.h"

/* Read the current slot again after waiting for its producers. */
struct pectin_blur_ops {
   struct mf_device *device;
   const struct pectin_stream_storage *streams;
};

struct pectin_render_ops {
   const struct pectin_texture_ops *textures;
   const struct pectin_pipelines *pipelines;
   const struct pectin_draw_job *job;
   const struct pectin_blur_ops *blur;
   /* The two initialized scratch arrays are exclusive under g_lock. */
   struct mf_rect (*touch)[512], (*full)[256];
   void (*trace)(const struct mfws_draw *, struct mf_rect clip, struct blur_region, bool tiled, int reach);
};

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_blur_ops, field) == offset, "blur " #field)
_Static_assert(_Alignof(struct pectin_blur_ops) == 8, "blur operations");
CHECK_OP(device, 0);
CHECK_OP(streams, 8);
_Static_assert(sizeof(struct pectin_blur_ops) == 16, "blur operations");
#undef CHECK_OP

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_render_ops, field) == offset, "render " #field)
_Static_assert(_Alignof(struct pectin_render_ops) == 8, "render operations");
CHECK_OP(textures, 0);
CHECK_OP(pipelines, 8);
CHECK_OP(job, 16);
CHECK_OP(blur, 24);
CHECK_OP(touch, 32);
CHECK_OP(full, 40);
CHECK_OP(trace, 48);
_Static_assert(sizeof(struct pectin_render_ops) == 56, "render operations");
#undef CHECK_OP
#endif
