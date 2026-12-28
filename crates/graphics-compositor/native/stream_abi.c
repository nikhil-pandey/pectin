/* Native storage and SDK operations for the command stream. */
#include "stream.h"
#include <dispatch/dispatch.h>
#include <mach/mach.h>
#include <os/lock.h>
#include <pthread.h>
#include <stddef.h>
#include <stdlib.h>
#include <time.h>

_Static_assert(sizeof(struct mf_stream_op) == 16 && _Alignof(struct mf_stream_op) == 8, "stream header");
_Static_assert(offsetof(struct mf_stream_op, bytes) == 0 && offsetof(struct mf_stream_op, kind) == 4, "stream fields");
_Static_assert(offsetof(struct mf_stream_op, object) == 8 && offsetof(struct mf_stream_op, data) == 16, "stream payload");

static os_unfair_lock record = OS_UNFAIR_LOCK_INIT, state = OS_UNFAIR_LOCK_INIT;
static pthread_mutex_t done_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t done = PTHREAD_COND_INITIALIZER;
static dispatch_semaphore_t wake;
static dispatch_once_t once;
static pthread_t worker;

uint64_t pectin_stream_time(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
void pectin_stream_record_lock(void) { os_unfair_lock_lock(&record); }
void pectin_stream_record_unlock(void) { os_unfair_lock_unlock(&record); }
void pectin_stream_state_lock(void) { os_unfair_lock_lock(&state); }
void pectin_stream_state_unlock(void) { os_unfair_lock_unlock(&state); }
void pectin_stream_done_lock(void) { pthread_mutex_lock(&done_lock); }
void pectin_stream_done_unlock(void) { pthread_mutex_unlock(&done_lock); }
void pectin_stream_wait(void) { pthread_cond_wait(&done, &done_lock); }
void pectin_stream_notify(void) { pthread_cond_broadcast(&done); }
bool pectin_stream_semaphore(void) { return (wake = dispatch_semaphore_create(0)) != NULL; }
void pectin_stream_signal(void) { dispatch_semaphore_signal(wake); }
void pectin_stream_sleep(void) { dispatch_semaphore_wait(wake, DISPATCH_TIME_FOREVER); }
void pectin_stream_once(void *ctx, void (*init)(void *)) { dispatch_once_f(&once, ctx, init); }
bool pectin_stream_here(void) { return pthread_equal(pthread_self(), worker); }
/* The fixed priority of the calling thread, 0 if it has none. */
static integer_t
fixed_priority(void)
{
   const mach_port_t self = pthread_mach_thread_np(pthread_self());
   thread_basic_info_data_t basic;
   policy_rr_info_data_t rr;
   mach_msg_type_number_t n = THREAD_BASIC_INFO_COUNT;
   if (thread_info(self, THREAD_BASIC_INFO, (thread_info_t)&basic, &n) || basic.policy != POLICY_RR)
      return 0;
   n = POLICY_RR_INFO_COUNT;
   return thread_info(self, THREAD_SCHED_RR_INFO, (thread_info_t)&rr, &n) ? 0 : rr.base_priority;
}

/* WindowServer's main thread runs at a fixed priority above all applications. What it waits for must not run below. */
static void
set_priority(integer_t wanted)
{
   if (!wanted)
      return;
   const mach_port_t self = pthread_mach_thread_np(pthread_self());
   thread_extended_policy_data_t fixed = { .timeshare = 0 };
   thread_precedence_policy_data_t by = { .importance = 0 };
   thread_policy_set(self, THREAD_EXTENDED_POLICY, (thread_policy_t)&fixed, THREAD_EXTENDED_POLICY_COUNT);
   const integer_t now = fixed_priority();
   if (now && now != wanted) {
      by.importance = wanted - now;
      thread_policy_set(self, THREAD_PRECEDENCE_POLICY, (thread_policy_t)&by, THREAD_PRECEDENCE_POLICY_COUNT);
   }
}

struct start {
   const char *name;
   void *(*run)(void *);
   void *arg;
   integer_t priority;
};

static void *
thread_main(void *arg)
{
   const struct start s = *(struct start *)arg;
   free(arg);
   pthread_setname_np(s.name);
   set_priority(s.priority);
   return s.run(s.arg);
}

/* At the fixed priority of the caller, who may have to wait for what the thread does. */
static bool
start_thread(pthread_t *thread, const char *name, void *(*run)(void *), void *arg)
{
   struct start *s = malloc(sizeof(*s));
   if (!s)
      return false;
   *s = (struct start){ name, run, arg, fixed_priority() };
   pthread_attr_t attr;
   pthread_attr_init(&attr);
   pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
   pthread_attr_setstacksize(&attr, 8u << 20);   /* shaders compile on it */
   const bool ok = !pthread_create(thread, &attr, thread_main, s);
   pthread_attr_destroy(&attr);
   if (!ok)
      free(s);
   return ok;
}

bool
pectin_stream_thread(bool main_worker, const char *name, void *(*run)(void *), void *arg)
{
   pthread_t thread;
   return start_thread(main_worker ? &worker : &thread, name, run, arg);
}
