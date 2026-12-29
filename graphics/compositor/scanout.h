/* Scanout adapters under g_lock. The order controller, display table and
 * borrowed client inputs are disjoint. Each callback runs synchronously,
 * keeps the lock held, never unwinds and retains no Rust storage. */
#ifndef PECTIN_SCANOUT_H
#define PECTIN_SCANOUT_H
#include "order.h"

struct pectin_scanout_ops {
   const struct pectin_order *order;
   struct pectin_displays *displays;
   struct pectin_output (*output)(void);
   struct pectin_surface (*fields)(const struct mfws_surface *);
   struct pectin_target_key (*target)(const struct mfws_surface *);
   struct pectin_scanout (*scanout)(const struct mfws_surface *);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool (*begin)(const struct mfws_surface *);
#endif
   bool (*copy)(const struct pectin_scanout *, const struct mf_rect *, uint32_t count, bool standalone);
   const struct pectin_draw_job *job;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   const struct mf_render_pipeline *(*pipeline)(uint64_t key);
   bool (*encode)(const struct pectin_draw_bindings *, const struct pectin_quad *);
   void (*store)(const struct mf_rect *, uint32_t count);
   void (*destroy)(bool reset_twin);
#else
   const struct pectin_pipelines *pipelines;
   void (*vertices)(const struct pectin_draw_bindings *, const struct pectin_quad *);
   struct mf_bo *twin;
#endif
};

/* Supply active surface fields and count initialized {x0, y0, x1, y1}
 * rectangles when the requested path uses them. The view exposes the current
 * job's initialized BO prefix only. No callback changes the display table. */
void pectin_detach_scanout(const struct pectin_scanout_ops *, bool initialized, uint32_t handle);
bool pectin_copy_scanout(const struct pectin_scanout_ops *, bool initialized, const struct mfws_surface *source,
                         const struct mfws_surface *display, const int (*rects)[4], int count);
bool pectin_present_scanout(const struct pectin_scanout_ops *, bool initialized, const struct mfws_surface *source,
                            uint32_t handle, const int (*rects)[4], int count);

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_scanout_ops, field) == offset, "scanout " #field)
_Static_assert(_Alignof(struct pectin_scanout_ops) == 8, "scanout ops");
CHECK_OP(order, 0);
CHECK_OP(displays, 8);
CHECK_OP(output, 16);
CHECK_OP(fields, 24);
CHECK_OP(target, 32);
CHECK_OP(scanout, 40);
#ifdef PECTIN_COMPOSITOR_COMPARISON
_Static_assert(sizeof(struct pectin_scanout_ops) == 104, "scripted scanout ops");
CHECK_OP(begin, 48);
CHECK_OP(copy, 56);
CHECK_OP(job, 64);
CHECK_OP(pipeline, 72);
CHECK_OP(encode, 80);
CHECK_OP(store, 88);
CHECK_OP(destroy, 96);
#else
_Static_assert(sizeof(struct pectin_scanout_ops) == 88, "scanout ops");
CHECK_OP(copy, 48);
CHECK_OP(job, 56);
CHECK_OP(pipelines, 64);
CHECK_OP(vertices, 72);
CHECK_OP(twin, 80);
#endif
#undef CHECK_OP
#endif
