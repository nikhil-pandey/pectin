/* WindowServer pass ordering. All transitions run under g_lock. */
#ifndef PECTIN_SCHEDULE_H
#define PECTIN_SCHEDULE_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct pectin_held_clear {
   uint64_t generation;
   uint32_t handle;
   bool active;
   float color[4];
};
struct pectin_clear_start { uint64_t generation; bool fold, submit; };
enum pectin_send {
   PECTIN_QUEUE,       /* target change, a clear can be held */
   PECTIN_DRAIN,       /* submit and wait for all work */
   PECTIN_FORCE,       /* emitting a held clear, no further deferral */
   PECTIN_SUBMIT,      /* all work, asynchronous on v2 */
   PECTIN_SUBMIT_OPEN, /* independent work may leave the desktop parked */
};
struct pectin_status { bool work, fused, pending, nowait; };

#ifdef PECTIN_COMPOSITOR_COMPARISON
struct pectin_clear_start pectin_begin_clear(struct pectin_held_clear *, uint32_t handle, uint64_t generation,
                                            bool same, bool load);
struct pectin_status pectin_schedule_status(const bool slots[24], bool active, bool parked, bool held, bool dead);
#endif

#define LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
LAYOUT(pectin_held_clear, 32, 8);
FIELD(pectin_held_clear, generation, 0);
FIELD(pectin_held_clear, handle, 8);
FIELD(pectin_held_clear, active, 12);
FIELD(pectin_held_clear, color, 16);
LAYOUT(pectin_clear_start, 16, 8);
FIELD(pectin_clear_start, generation, 0);
FIELD(pectin_clear_start, fold, 8);
FIELD(pectin_clear_start, submit, 9);
LAYOUT(pectin_status, 4, 1);
FIELD(pectin_status, work, 0);
FIELD(pectin_status, fused, 1);
FIELD(pectin_status, pending, 2);
FIELD(pectin_status, nowait, 3);
#undef FIELD
#undef LAYOUT
#endif
