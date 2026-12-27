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
enum { PECTIN_TAKE_NONE, PECTIN_TAKE_HELD, PECTIN_TAKE_OPEN };
struct pectin_target { bool parked, active, same_parked, same_open, passes, before; };
struct pectin_switch { bool restore, submit, try_park; };
struct pectin_clear_pass { bool submit, replace, begin; };

enum pectin_send {
   PECTIN_QUEUE,       /* target change, a clear can be held */
   PECTIN_DRAIN,       /* submit and wait for all work */
   PECTIN_FORCE,       /* emitting a held clear, no further deferral */
   PECTIN_SUBMIT,      /* all work, asynchronous on v2 */
   PECTIN_SUBMIT_OPEN, /* independent work may leave the desktop parked */
};
struct pectin_flush { bool restore, force, wait; };
struct pectin_status { bool work, fused, pending, nowait; };

struct pectin_clear_start pectin_begin_clear(struct pectin_held_clear *, uint32_t handle, uint64_t generation,
                                     bool same, bool load);
bool pectin_needs_clear(const struct pectin_held_clear *, uint32_t handle, bool same,
                        const uint32_t *reads, uint32_t count);
uint32_t pectin_take_clear(struct pectin_held_clear *, bool dead, bool same, const float *open);
struct pectin_switch pectin_switch_target(struct pectin_target);
struct pectin_clear_pass pectin_clear_pass(bool active, uint32_t draws, bool same);
struct pectin_flush pectin_flush_plan(uint32_t request, bool asynchronous);
struct pectin_status pectin_schedule_status(const bool slots[24], bool active, bool parked, bool held, bool dead);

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
LAYOUT(pectin_target, 6, 1);
FIELD(pectin_target, parked, 0);
FIELD(pectin_target, active, 1);
FIELD(pectin_target, same_parked, 2);
FIELD(pectin_target, same_open, 3);
FIELD(pectin_target, passes, 4);
FIELD(pectin_target, before, 5);
LAYOUT(pectin_switch, 3, 1);
FIELD(pectin_switch, restore, 0);
FIELD(pectin_switch, submit, 1);
FIELD(pectin_switch, try_park, 2);
LAYOUT(pectin_clear_pass, 3, 1);
FIELD(pectin_clear_pass, submit, 0);
FIELD(pectin_clear_pass, replace, 1);
FIELD(pectin_clear_pass, begin, 2);
LAYOUT(pectin_flush, 3, 1);
FIELD(pectin_flush, restore, 0);
FIELD(pectin_flush, force, 1);
FIELD(pectin_flush, wait, 2);
LAYOUT(pectin_status, 4, 1);
FIELD(pectin_status, work, 0);
FIELD(pectin_status, fused, 1);
FIELD(pectin_status, pending, 2);
FIELD(pectin_status, nowait, 3);
#undef FIELD
#undef LAYOUT
#endif
