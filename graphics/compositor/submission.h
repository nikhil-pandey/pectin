/* Private compositor queue state. The caller holds g_lock during transitions. */
#ifndef PECTIN_SUBMISSION_H
#define PECTIN_SUBMISSION_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct pectin_slots { int current, next, last, parked; };
struct pectin_recovery { uint64_t last_failure, next_pause, delay; uint32_t failures; };

_Static_assert(sizeof(struct pectin_slots) == 16 && _Alignof(struct pectin_slots) == 4 &&
               offsetof(struct pectin_slots, current) == 0 && offsetof(struct pectin_slots, next) == 4 &&
               offsetof(struct pectin_slots, last) == 8 && offsetof(struct pectin_slots, parked) == 12, "slots");
_Static_assert(sizeof(struct pectin_recovery) == 32 && _Alignof(struct pectin_recovery) == 8 &&
               offsetof(struct pectin_recovery, last_failure) == 0 && offsetof(struct pectin_recovery, next_pause) == 8 &&
               offsetof(struct pectin_recovery, delay) == 16 && offsetof(struct pectin_recovery, failures) == 24,
               "recovery");

struct pectin_slots pectin_park(struct pectin_slots);
struct pectin_slots pectin_submitted(struct pectin_slots);
struct pectin_slots pectin_restore(struct pectin_slots);
struct pectin_recovery pectin_failure(struct pectin_recovery, uint64_t now);
void pectin_visit_slots(int start, const void *context, void (*visit)(const void *, int));

struct pectin_closing { uint32_t draws; bool clear, held, forcing, target; };
struct pectin_dispatch {
   bool (*encode)(void *);
   void (*destroy)(void *);
   bool (*wait)(void *);
   uint64_t (*submit)(void *);
   void (*publish)(void *, uint64_t);
   void (*fail)(void *, bool);
};

_Static_assert(sizeof(struct pectin_closing) == 8 && _Alignof(struct pectin_closing) == 4 &&
               offsetof(struct pectin_closing, draws) == 0 && offsetof(struct pectin_closing, clear) == 4 &&
               offsetof(struct pectin_closing, held) == 5 && offsetof(struct pectin_closing, forcing) == 6 &&
               offsetof(struct pectin_closing, target) == 7, "closing batch");
_Static_assert(sizeof(struct pectin_dispatch) == 48 && _Alignof(struct pectin_dispatch) == 8 &&
               offsetof(struct pectin_dispatch, encode) == 0 && offsetof(struct pectin_dispatch, destroy) == 8 &&
               offsetof(struct pectin_dispatch, wait) == 16 && offsetof(struct pectin_dispatch, submit) == 24 &&
               offsetof(struct pectin_dispatch, publish) == 32 && offsetof(struct pectin_dispatch, fail) == 40,
               "dispatch");

bool pectin_can_hold(struct pectin_closing);
bool pectin_empty(struct pectin_closing);
void pectin_dispatch_batch(void *context, struct pectin_dispatch operations);
#endif
