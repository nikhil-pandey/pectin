/* Private compositor order under g_lock. The controller's mutable fields
 * point to disjoint initialized storage. Current, next and last are valid
 * slot indices, and parked is a valid slot or -1. Native operations run
 * synchronously, keep the lock, do not unwind and leave storage in place.
 * Query hooks must not mutate the controller. */
#ifndef PECTIN_ORDER_H
#define PECTIN_ORDER_H
#include "flight.h"
#include "recording.h"
#include "schedule.h"

struct batch;
struct pectin_order {
   struct batch *open, *parked;
   struct pectin_flights *queue;
   struct pectin_held_clear *held;
   bool *cache;
   const enum mf_load_action *load;
   const float (*color)[4]; /* initialized when the open job clears */
   struct pectin_switches *switches;
   const char *switch_file; /* NULL unless diagnostics are enabled */
   const struct pectin_pool *pool;
   const struct pectin_finish *finish;
};

_Static_assert(sizeof(enum mf_load_action) == 4 && _Alignof(enum mf_load_action) == 4 && MF_LOAD_CLEAR == 2,
               "native clear action");
_Static_assert(PECTIN_QUEUE == 0 && PECTIN_DRAIN == 1 && PECTIN_FORCE == 2 && PECTIN_SUBMIT == 3 &&
               PECTIN_SUBMIT_OPEN == 4, "send mode");
#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_FIELD(pectin_order, open, 0);
CHECK_FIELD(pectin_order, parked, 8);
CHECK_FIELD(pectin_order, queue, 16);
CHECK_FIELD(pectin_order, held, 24);
CHECK_FIELD(pectin_order, cache, 32);
CHECK_FIELD(pectin_order, load, 40);
CHECK_FIELD(pectin_order, color, 48);
CHECK_FIELD(pectin_order, pool, 72);
CHECK_FIELD(pectin_order, finish, 80);
CHECK_FIELD(pectin_order, switches, 56);
CHECK_FIELD(pectin_order, switch_file, 64);
CHECK_LAYOUT(pectin_order, 88, 8);
#undef CHECK_LAYOUT
#undef CHECK_FIELD
#endif
