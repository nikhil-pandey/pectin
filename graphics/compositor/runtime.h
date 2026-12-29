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

/* Setup runs under g_lock. Keep the native device and backend alive for
 * all subsequent use. No callback accesses the queue's slot indices. */
enum { PECTIN_WS_DEVICE_FAILED, PECTIN_WS_BUFFERS_FAILED, PECTIN_WS_READY };
struct pectin_setup {
   struct mf_device *device;
   bool (*cache)(struct mf_device *, const char *);
   bool (*allocate)(int slot);
   void (*report)(uint32_t status); /* NULL for a replacement test backend */
};
bool pectin_ws_initialize(struct pectin_setup, struct pectin_slots *, bool attached,
                          const struct mf_backend_ops *, void *backend, const char *directory);

bool pectin_ws_dead(void);
void pectin_ws_force_backend(void);
void pectin_ws_backend_ready(bool ready);
#ifdef PECTIN_COMPOSITOR_COMPARISON
uint32_t pectin_ws_probe(uint8_t (*environment)(void), uint64_t (*clock)(void));
bool pectin_ws_resume(struct pectin_recovery *, uint64_t (*clock)(void));
#else
uint32_t pectin_ws_probe(uint8_t (*environment)(void));
bool pectin_ws_resume(struct pectin_recovery *);
#endif
struct pectin_ws_failure pectin_ws_failure(struct pectin_recovery *, struct pectin_held_clear *, uint64_t now);
struct pectin_order;
struct drawn;
struct pectin_ws_failure pectin_ws_failed_job(const struct pectin_order *, struct drawn *, struct pectin_recovery *);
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
CHECK_LAYOUT(pectin_setup, 32, 8);
CHECK_FIELD(pectin_setup, device, 0);
CHECK_FIELD(pectin_setup, cache, 8);
CHECK_FIELD(pectin_setup, allocate, 16);
CHECK_FIELD(pectin_setup, report, 24);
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
