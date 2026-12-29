/* Private compositor runtime. Production entries enter unlocked and Rust
 * acquires g_lock where required. For the scripted comparison, the caller
 * holds g_lock around individual operations as specified below. */
#ifndef PECTIN_RUNTIME_H
#define PECTIN_RUNTIME_H
#include "flight.h"
#include "schedule.h"
#include <stdio.h>

enum { PECTIN_WS_OFF, PECTIN_WS_ON, PECTIN_WS_CHECK_RESUME };
struct pectin_switches { uint64_t next; uint8_t bytes[256]; };
struct pectin_ws_statistics {
   uint64_t draws, declined, failures, tris, fused_encs, hw_clears;
   struct pectin_timing timing;
};

/* Enter unlocked. The two mutex callbacks bracket synchronous, non-reentrant
 * operations. Only the lock holder may use recovery and the resume log.
 * The scripted clock must also work outside the lock. */
struct pectin_session {
   void (*lock)(void);
   void (*unlock)(void);
   uint8_t (*environment)(void);
   void (*resumed)(void);
   struct pectin_recovery *recovery;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   uint64_t (*clock)(void);
#endif
};
bool pectin_ws_enabled(const struct pectin_session *);

/* Setup runs under g_lock. The device, IOKit client, initialized flag,
 * indices and stream pointers are disjoint. The production flag is a
 * process-lifetime atomic byte. Keep the device and backend
 * alive through teardown. Synchronous callbacks never access the indices
 * or reenter setup. The optional log and directory paths are terminated. */
enum { PECTIN_WS_DEVICE_FAILED, PECTIN_WS_BUFFERS_FAILED, PECTIN_WS_READY };
#ifdef PECTIN_COMPOSITOR_COMPARISON
struct pectin_setup_streams {
   struct mf_bo **compact, **vertex, **params;
};
#endif
struct pectin_setup {
   struct mf_device *device;
   struct mf_iokit *client;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool *initialized;
#else
   _Atomic bool *initialized;
#endif
   struct pectin_slots *slots;
   FILE *(*open_log)(uint32_t conn);
   void (*backend_log)(const char *path);
   void (*cache)(bool enabled);
   void (*report)(uint32_t status);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct pectin_setup_streams (*streams)(int slot);
#else
   const struct pectin_stream_storage *streams;
#endif
};
#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_ws_install_backend(const struct pectin_setup *, const struct mf_backend_ops *,
                               void *backend, const char *log, const char *directory);

bool pectin_ws_dead(void);
bool pectin_ws_initialize(const struct pectin_setup *, uint32_t conn);
void pectin_ws_force_backend(void);
void pectin_ws_backend_ready(bool ready);
uint32_t pectin_ws_probe(uint8_t (*environment)(void), uint64_t (*clock)(void));
bool pectin_ws_resume(struct pectin_recovery *, uint64_t (*clock)(void));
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
#else
/* Production entries start unlocked. The context and its four tables
 * are immutable and process-wide. The mutex protects their mutable state.
 * Surface, receipt and damage lifetimes are specified by mfws.h. */
struct pectin_context {
   const struct pectin_session *session;
   const struct pectin_setup *setup;
   const struct pectin_pool *pool;
   const struct pectin_scanout_ops *scanout;
};
bool pectin_ws_install_backend(const struct pectin_context *, const struct mf_backend_ops *,
                               void *backend, const char *log, const char *directory);
void pectin_record_write(const struct pectin_context *, uint32_t handle, uint64_t generation);
void pectin_attach_scanout(const struct pectin_context *, const struct mfws_surface *src,
                           const struct mfws_surface *bgra);
void pectin_detach_scanout(const struct pectin_context *, uint32_t handle);
bool pectin_copy_scanout(const struct pectin_context *, const struct mfws_surface *src,
                         const struct mfws_surface *bgra, const int (*rects)[4], int count);
bool pectin_present_scanout(const struct pectin_context *, const struct mfws_surface *src,
                            uint32_t handle, const int (*rects)[4], int count);
bool pectin_order_take(const struct pectin_context *, const struct mfws_surface *);
bool pectin_join_part(const struct pectin_context *, const struct mfws_surface *, struct mf_job *, uint64_t *receipt);
bool pectin_end_encoding(const struct pectin_context *);
uint64_t pectin_order_nowait(const struct pectin_context *);
void pectin_order_submit(const struct pectin_context *);
void pectin_submit_others(const struct pectin_context *, const struct mfws_surface *);
void pectin_submit_before(const struct pectin_context *, struct mfws_ref dst, uint64_t pixels,
                          const struct mfws_ref *reads, uint32_t count);
void pectin_flush(const struct pectin_context *, uintptr_t caller);
/* A disabled selective flush releases the diagnostic lock before returning
 * false so mfws_flush can recapture the native caller. */
bool pectin_try_flush_for(const struct pectin_context *, uintptr_t caller,
                          const uint32_t *handles, uint32_t count, bool diagnostics);
struct pectin_ws_statistics pectin_ws_statistics(const char **status);
#endif

#define CHECK_LAYOUT(type, size, alignment) \
   _Static_assert(sizeof(struct type) == size && _Alignof(struct type) == alignment, #type)
#define CHECK_FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_LAYOUT(pectin_session, 48, 8);
CHECK_FIELD(pectin_session, clock, 40);
#else
CHECK_LAYOUT(pectin_session, 40, 8);
CHECK_LAYOUT(pectin_context, 32, 8);
CHECK_FIELD(pectin_context, session, 0);
CHECK_FIELD(pectin_context, setup, 8);
CHECK_FIELD(pectin_context, pool, 16);
CHECK_FIELD(pectin_context, scanout, 24);
#endif
CHECK_FIELD(pectin_session, lock, 0);
CHECK_FIELD(pectin_session, unlock, 8);
CHECK_FIELD(pectin_session, environment, 16);
CHECK_FIELD(pectin_session, resumed, 24);
CHECK_FIELD(pectin_session, recovery, 32);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_LAYOUT(pectin_setup_streams, 24, 8);
CHECK_FIELD(pectin_setup_streams, compact, 0);
CHECK_FIELD(pectin_setup_streams, vertex, 8);
CHECK_FIELD(pectin_setup_streams, params, 16);
#endif
#ifndef PECTIN_COMPOSITOR_COMPARISON
_Static_assert(sizeof(_Atomic bool) == 1 && _Alignof(_Atomic bool) == 1, "Rust AtomicBool");
#endif
CHECK_LAYOUT(pectin_setup, 72, 8);
CHECK_FIELD(pectin_setup, device, 0);
CHECK_FIELD(pectin_setup, client, 8);
CHECK_FIELD(pectin_setup, initialized, 16);
CHECK_FIELD(pectin_setup, slots, 24);
CHECK_FIELD(pectin_setup, open_log, 32);
CHECK_FIELD(pectin_setup, backend_log, 40);
CHECK_FIELD(pectin_setup, cache, 48);
CHECK_FIELD(pectin_setup, report, 56);
CHECK_FIELD(pectin_setup, streams, 64);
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
