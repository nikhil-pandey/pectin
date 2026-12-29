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

struct pectin_job_view;
struct pectin_order {
   struct pectin_recording *open, *parked;
   struct pectin_flights *queue;
   struct pectin_held_clear *held;
   bool *cache;
   const enum mf_load_action *load;
   const float (*color)[4]; /* initialized when the open job clears */
#ifdef PECTIN_COMPOSITOR_COMPARISON
   bool (*asynchronous)(void);
   bool (*off)(const char *);
#else
   struct pectin_switches *switches;
   void (*read)(uint8_t *, size_t);
#endif
   void (*copy_job)(bool restoring);
#ifdef PECTIN_COMPOSITOR_COMPARISON
   void (*save_clear)(void);
   bool (*begin_clear)(void);
   void (*finish)(bool discard, bool used_cache);
   void (*wait)(void);
   uint64_t (*clock)(void);
   void (*elapsed)(uint64_t ns);
#else
   const struct pectin_pool *pool;
   const struct pectin_finish *finish;
   struct pectin_job_view (*candidate)(bool parked);
#endif
};

/* Only the active candidate is queried. Home and batch coincide for an
 * open job. The buffer array is embedded in batch. Inline wrappers retain
 * addresses relative to home after a copy. External wrappers and reads
 * stay live through the query. Neither query callback mutates the job. */
struct pectin_read_raster { uint32_t handle, va, offset, width, height, pitch; };
struct pectin_job_view {
   const void *home, *batch;
   size_t size;
   struct mf_bo *const *buffers;
   uint32_t count, twin;
   struct mfws_ref target;
#ifdef PECTIN_COMPOSITOR_COMPARISON
   struct mfws_ref dst;
   const struct mfws_ref *reads;
   uint32_t nreads;
   struct pectin_read_raster raster;
   const void *rect;
   bool (*touches)(const void *, const void *);
   bool (*tracing)(void);
#else
   const struct mf_job *job;
   bool failed, second_store, copy; /* always from the open job */
#endif
   void (*trace)(uint32_t, bool, bool, bool);
};

enum { PECTIN_ORDER_REJECT, PECTIN_ORDER_REPLACE, PECTIN_ORDER_BEGIN };
#ifdef PECTIN_COMPOSITOR_COMPARISON
void pectin_order_switch(const struct pectin_order *, const struct pectin_target_key *dst, struct pectin_batch,
                         uint64_t pixels, const struct pectin_job_view *);
#else
void pectin_submit_before(const struct pectin_order *, struct mfws_ref dst, uint64_t pixels,
                          const struct mfws_ref *reads, uint32_t count);
#endif
bool pectin_order_submit(const struct pectin_order *, uint32_t mode);
void pectin_order_restore(const struct pectin_order *);
void pectin_order_replay(const struct pectin_order *);
uint64_t pectin_order_nowait(const struct pectin_order *);
#ifdef PECTIN_COMPOSITOR_COMPARISON
bool pectin_order_flush_for(const struct pectin_order *, const uint32_t *handles, uint32_t count);
#endif
/* Enter unlocked. A disabled selective flush returns false after releasing
 * the diagnostic lock so mfws_flush can capture its own caller. */
struct pectin_session;
void pectin_flush(const struct pectin_session *, const struct pectin_order *, uintptr_t caller);
bool pectin_try_flush_for(const struct pectin_session *, const struct pectin_order *, uintptr_t caller,
                          const uint32_t *handles, uint32_t count, bool diagnostics);
#ifdef PECTIN_COMPOSITOR_COMPARISON
uint32_t pectin_order_clear(const struct pectin_order *, struct pectin_target_key);
bool pectin_order_take(const struct pectin_order *, struct pectin_target_key, bool held_matches);
#else
/* Enter unlocked. The initialized and nonzero handle checks precede g_lock. */
bool pectin_order_take(const struct pectin_order *, const struct pectin_session *, bool initialized,
                       const struct mfws_surface *);
#endif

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
CHECK_FIELD(pectin_order, copy_job, 72);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_FIELD(pectin_order, save_clear, 80);
CHECK_FIELD(pectin_order, finish, 96);
CHECK_FIELD(pectin_order, begin_clear, 88);
CHECK_FIELD(pectin_order, asynchronous, 56);
CHECK_FIELD(pectin_order, off, 64);
CHECK_FIELD(pectin_order, wait, 104);
CHECK_LAYOUT(pectin_order, 128, 8);
CHECK_FIELD(pectin_order, clock, 112);
CHECK_FIELD(pectin_order, elapsed, 120);
#else
CHECK_FIELD(pectin_order, pool, 80);
CHECK_FIELD(pectin_order, finish, 88);
CHECK_FIELD(pectin_order, switches, 56);
CHECK_FIELD(pectin_order, read, 64);
CHECK_FIELD(pectin_order, candidate, 96);
CHECK_LAYOUT(pectin_order, 104, 8);
#endif
CHECK_LAYOUT(pectin_read_raster, 24, 4);
CHECK_FIELD(pectin_read_raster, handle, 0);
CHECK_FIELD(pectin_read_raster, va, 4);
CHECK_FIELD(pectin_read_raster, offset, 8);
CHECK_FIELD(pectin_read_raster, width, 12);
CHECK_FIELD(pectin_read_raster, height, 16);
CHECK_FIELD(pectin_read_raster, pitch, 20);
CHECK_FIELD(pectin_job_view, home, 0);
CHECK_FIELD(pectin_job_view, batch, 8);
CHECK_FIELD(pectin_job_view, size, 16);
CHECK_FIELD(pectin_job_view, buffers, 24);
CHECK_FIELD(pectin_job_view, count, 32);
CHECK_FIELD(pectin_job_view, twin, 36);
CHECK_FIELD(pectin_job_view, target, 40);
#ifdef PECTIN_COMPOSITOR_COMPARISON
CHECK_FIELD(pectin_job_view, dst, 48);
CHECK_FIELD(pectin_job_view, reads, 56);
CHECK_FIELD(pectin_job_view, nreads, 64);
CHECK_FIELD(pectin_job_view, raster, 68);
CHECK_FIELD(pectin_job_view, rect, 96);
CHECK_LAYOUT(pectin_job_view, 128, 8);
CHECK_FIELD(pectin_job_view, touches, 104);
CHECK_FIELD(pectin_job_view, tracing, 112);
CHECK_FIELD(pectin_job_view, trace, 120);
#else
CHECK_LAYOUT(pectin_job_view, 72, 8);
CHECK_FIELD(pectin_job_view, job, 48);
CHECK_FIELD(pectin_job_view, failed, 56);
CHECK_FIELD(pectin_job_view, second_store, 57);
CHECK_FIELD(pectin_job_view, copy, 58);
CHECK_FIELD(pectin_job_view, trace, 64);
#endif
#undef CHECK_LAYOUT
#undef CHECK_FIELD
#endif
