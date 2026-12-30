/* Native storage and SDK operations for the command stream. */
#include "stream.h"
#include <dispatch/dispatch.h>
#include <mach/mach.h>
#include <os/lock.h>
#include <pthread.h>
#include <stddef.h>
#include <time.h>

_Static_assert(sizeof(struct mf_stream_op) == 16 && _Alignof(struct mf_stream_op) == 8, "stream header");
_Static_assert(offsetof(struct mf_stream_op, bytes) == 0 && offsetof(struct mf_stream_op, kind) == 4, "stream fields");
_Static_assert(offsetof(struct mf_stream_op, object) == 8 && offsetof(struct mf_stream_op, data) == 16, "stream payload");

static os_unfair_lock record = OS_UNFAIR_LOCK_INIT, state = OS_UNFAIR_LOCK_INIT;
static pthread_mutex_t done_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t done = PTHREAD_COND_INITIALIZER;
static dispatch_semaphore_t wake;

/* Rust uses libdispatch and pthreads directly. Check the storage against
 * both the Darwin SDK and the host stream fixture. */
_Static_assert(sizeof(dispatch_once_t) == 8 && _Alignof(dispatch_once_t) == 8, "dispatch predicate");
_Static_assert(sizeof(pthread_t) == 8 && _Alignof(pthread_t) == 8, "pthread handle");
_Static_assert(sizeof(pthread_attr_t) <= 64 && _Alignof(pthread_attr_t) <= 8, "pthread attributes");
_Static_assert(sizeof(integer_t) == 4 && sizeof(mach_port_t) == 4, "Mach policy fields");
#ifdef __APPLE__
_Static_assert(PTHREAD_CREATE_DETACHED == 2, "Darwin detached thread");
#else
_Static_assert(PTHREAD_CREATE_DETACHED == 1, "Linux detached thread");
#endif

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

/* The fixed priority of the calling thread, 0 if it has none. */
integer_t
pectin_stream_fixed_priority(void)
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

uint32_t
pectin_stream_set_fixed(void)
{
   const mach_port_t self = pthread_mach_thread_np(pthread_self());
   thread_extended_policy_data_t fixed = { .timeshare = 0 };
   thread_policy_set(self, THREAD_EXTENDED_POLICY, (thread_policy_t)&fixed, THREAD_EXTENDED_POLICY_COUNT);
   return self;
}

void
pectin_stream_precedence(uint32_t self, integer_t importance)
{
   thread_precedence_policy_data_t by = { .importance = importance };
   thread_policy_set(self, THREAD_PRECEDENCE_POLICY, (thread_policy_t)&by, THREAD_PRECEDENCE_POLICY_COUNT);
}
