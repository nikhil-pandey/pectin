/* Private compositor runtime. Enter unlocked. Rust acquires g_lock
 * around individual operations as required. */
#ifndef PECTIN_RUNTIME_H
#define PECTIN_RUNTIME_H
#include "flight.h"
#include "schedule.h"
#include <stdio.h>

struct pectin_switches { uint64_t next; uint8_t bytes[256]; };
struct pectin_ws_statistics {
   uint64_t draws, declined, failures, tris, fused_encs, hw_clears;
   struct pectin_timing timing;
};

/* Enter unlocked. The two mutex callbacks bracket synchronous, non-reentrant
 * operations. Only the lock holder may use recovery and the resume log. */
struct pectin_session {
   void (*lock)(void);
   void (*unlock)(void);
   uint8_t (*environment)(void);
   struct pectin_recovery *recovery;
};

/* Setup runs under g_lock. The device, IOKit client, initialized flag,
 * indices and stream pointers are disjoint. The production flag is a
 * process-lifetime atomic byte. Keep the device and backend
 * alive through teardown. Synchronous callbacks never access the indices
 * or reenter setup. The optional log and directory paths are terminated. */
enum { PECTIN_WS_DEVICE_FAILED, PECTIN_WS_BUFFERS_FAILED, PECTIN_WS_READY };
struct pectin_setup {
   struct mf_device *device;
   struct mf_iokit *client;
   _Atomic bool *initialized;
   struct pectin_slots *slots;
   FILE *(*open_log)(uint32_t conn);
   void (*backend_log)(const char *path);
   const struct pectin_stream_storage *streams;
};
/* The immutable table and nested operation tables live for the process.
 * Rust implements the public mfws.h entries. The two native flush wrappers
 * capture the caller address before entering the locked controller. */
struct pectin_context {
   const struct pectin_draw_ops *draw;
   const struct pectin_pool *pool;
   const struct pectin_scanout_ops *scanout;
};
extern const struct pectin_context pectin_ws_context;
bool pectin_ws_client_info(uint32_t *version, uint32_t *qpus);
uint32_t pectin_ws_last_kr(const struct mf_iokit *);
void pectin_ws_log_line(const char *line);
void pectin_flush(const struct pectin_context *, uintptr_t caller);
/* A disabled selective flush releases the diagnostic lock before returning
 * false so mfws_flush can recapture the native caller. */
bool pectin_try_flush_for(const struct pectin_context *, uintptr_t caller,
                          const uint32_t *handles, uint32_t count, bool diagnostics);
struct pectin_ws_report { char bytes[256]; };
struct pectin_ws_report pectin_ws_statistics(void);

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
CHECK_FIELD(pectin_session, lock, 0);
CHECK_FIELD(pectin_session, unlock, 8);
CHECK_FIELD(pectin_session, environment, 16);
CHECK_LAYOUT(pectin_session, 32, 8);
CHECK_FIELD(pectin_session, recovery, 24);
CHECK_LAYOUT(pectin_context, 24, 8);
CHECK_FIELD(pectin_context, draw, 0);
CHECK_FIELD(pectin_context, pool, 8);
CHECK_FIELD(pectin_context, scanout, 16);
CHECK_LAYOUT(pectin_ws_report, 256, 1);
CHECK_FIELD(pectin_ws_report, bytes, 0);
_Static_assert(sizeof(_Atomic bool) == 1 && _Alignof(_Atomic bool) == 1, "Rust AtomicBool");
CHECK_LAYOUT(pectin_setup, 56, 8);
CHECK_FIELD(pectin_setup, streams, 48);
CHECK_FIELD(pectin_setup, device, 0);
CHECK_FIELD(pectin_setup, client, 8);
CHECK_FIELD(pectin_setup, initialized, 16);
CHECK_FIELD(pectin_setup, slots, 24);
CHECK_FIELD(pectin_setup, open_log, 32);
CHECK_FIELD(pectin_setup, backend_log, 40);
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
