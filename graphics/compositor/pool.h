/* Job-pool operations under g_lock leave the scanout pairing table unchanged.
 * Native slot and BO storage remains live through GPU completion. */
#ifndef PECTIN_POOL_H
#define PECTIN_POOL_H
#include "order.h"

struct pectin_pool {
   const struct pectin_order *order;
   const struct pectin_displays *displays;
   /* These distinct native destinations retain every client byte.
    * Jobs retain the addresses of the two inline wrappers until retirement. */
   struct mfws_surface *held, *saved;
   const struct pectin_stream_storage *streams;
   struct mf_bo *dst, *twin;
   uint32_t *foreign_count;
   char *blur;
};

_Static_assert(_Alignof(struct pectin_pool) == 8, "pool operations");
#define CHECK_OP(field, offset) _Static_assert(offsetof(struct pectin_pool, field) == offset, "pool " #field)
CHECK_OP(order, 0);
CHECK_OP(displays, 8);
_Static_assert(sizeof(struct pectin_pool) == 72 && MF_LOAD_LOAD == 1 && MF_LOAD_CLEAR == 2, "pool operations");
CHECK_OP(held, 16);
CHECK_OP(saved, 24);
CHECK_OP(streams, 32);
CHECK_OP(dst, 40);
CHECK_OP(twin, 48);
CHECK_OP(foreign_count, 56);
CHECK_OP(blur, 64);
#undef CHECK_OP
#endif
