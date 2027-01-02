/* Scanout adapters under g_lock. The order controller, display table and
 * borrowed client inputs are disjoint. Each callback runs synchronously,
 * keeps the lock held, never unwinds and retains no Rust storage. */
#ifndef PECTIN_SCANOUT_H
#define PECTIN_SCANOUT_H
#include "order.h"

struct pectin_scanout_ops {
   const struct pectin_order *order;
   struct pectin_displays *displays;
   const struct pectin_draw_job *job;
   const struct pectin_pipelines *pipelines;
   struct mf_bo *twin;
   const bool *second;
};

#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_scanout_ops, field) == offset, "scanout " #field)
_Static_assert(_Alignof(struct pectin_scanout_ops) == 8, "scanout ops");
CHECK_OP(order, 0);
CHECK_OP(displays, 8);
_Static_assert(sizeof(struct pectin_scanout_ops) == 48, "scanout ops");
CHECK_OP(job, 16);
CHECK_OP(pipelines, 24);
CHECK_OP(twin, 32);
CHECK_OP(second, 40);
#undef CHECK_OP
#endif
