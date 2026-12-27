/* Private compositor queue state. The caller holds g_lock during transitions. */
#ifndef PECTIN_SUBMISSION_H
#define PECTIN_SUBMISSION_H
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
#endif
