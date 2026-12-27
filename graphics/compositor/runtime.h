/* Private compositor runtime. Probe, dead and statistics may run before
 * g_lock. The caller holds it for all other operations. */
#ifndef PECTIN_RUNTIME_H
#define PECTIN_RUNTIME_H
#include "flight.h"
#include "schedule.h"

enum { PECTIN_WS_OFF, PECTIN_WS_ON, PECTIN_WS_CHECK_RESUME };
struct pectin_ws_failure { uint64_t number, seconds; };
struct pectin_switches { uint64_t next; uint8_t bytes[256]; };
struct pectin_ws_statistics {
   uint64_t draws, declined, failures, tris, fused_encs, hw_clears;
   struct pectin_timing timing;
};

uint32_t pectin_ws_probe(uint8_t (*environment)(void), uint64_t (*clock)(void));
bool pectin_ws_dead(void);
void pectin_ws_force_backend(void);
void pectin_ws_backend_ready(bool ready);
bool pectin_ws_resume(struct pectin_recovery *, uint64_t (*clock)(void));
struct pectin_ws_failure pectin_ws_failure(struct pectin_recovery *, struct pectin_held_clear *, uint64_t now);
bool pectin_ws_off(struct pectin_switches *, uint64_t now, const char *word, void (*read)(uint8_t *, size_t));

void pectin_ws_drawn(uint32_t vertices, bool clear);
bool pectin_ws_end_encoding(struct pectin_status);
uint32_t pectin_ws_log_decline(void);
void pectin_ws_declined(void);
void pectin_ws_elapsed(uint64_t start, uint64_t end, bool waiting);
struct pectin_ws_statistics pectin_ws_statistics(void);

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_LAYOUT(pectin_ws_failure, 16, 8);
CHECK_FIELD(pectin_ws_failure, number, 0);
CHECK_FIELD(pectin_ws_failure, seconds, 8);
CHECK_LAYOUT(pectin_switches, 264, 8);
CHECK_FIELD(pectin_switches, next, 0);
CHECK_FIELD(pectin_switches, bytes, 8);
CHECK_LAYOUT(pectin_ws_statistics, 80, 8);
CHECK_FIELD(pectin_ws_statistics, draws, 0);
CHECK_FIELD(pectin_ws_statistics, declined, 8);
CHECK_FIELD(pectin_ws_statistics, failures, 16);
CHECK_FIELD(pectin_ws_statistics, tris, 24);
CHECK_FIELD(pectin_ws_statistics, fused_encs, 32);
CHECK_FIELD(pectin_ws_statistics, hw_clears, 40);
CHECK_FIELD(pectin_ws_statistics, timing, 48);
#undef CHECK_LAYOUT
#undef CHECK_FIELD
#endif
