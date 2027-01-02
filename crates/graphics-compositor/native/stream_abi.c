/* Native storage and SDK checks for the command stream. */
#include "stream.h"
#include <pthread.h>
#include <stddef.h>
#include <time.h>
#ifdef __APPLE__
#include <dispatch/dispatch.h>
#include <mach/mach.h>
#include <os/lock.h>
#else
#include <errno.h>
#include <semaphore.h>
#endif

_Static_assert(sizeof(struct mf_stream_op) == 16 && _Alignof(struct mf_stream_op) == 8, "stream header");
_Static_assert(offsetof(struct mf_stream_op, bytes) == 0 && offsetof(struct mf_stream_op, kind) == 4, "stream fields");
_Static_assert(offsetof(struct mf_stream_op, object) == 8 && offsetof(struct mf_stream_op, data) == 16, "stream payload");

/* Keep the native initializers and share only addresses with Rust. */
#ifdef __APPLE__
typedef os_unfair_lock stream_lock;
static stream_lock record = OS_UNFAIR_LOCK_INIT, state = OS_UNFAIR_LOCK_INIT;
os_unfair_lock pectin_damage_lock = OS_UNFAIR_LOCK_INIT;
#else
typedef pthread_mutex_t stream_lock;
static stream_lock record = PTHREAD_MUTEX_INITIALIZER, state = PTHREAD_MUTEX_INITIALIZER;
pthread_mutex_t pectin_stream_once_lock = PTHREAD_MUTEX_INITIALIZER;
sem_t pectin_stream_wake;
#endif
static pthread_mutex_t done_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t done = PTHREAD_COND_INITIALIZER;
const struct stream_locks {
   stream_lock *record, *state;
   pthread_mutex_t *done_lock;
   pthread_cond_t *done;
} pectin_stream_locks = { &record, &state, &done_lock, &done };

_Static_assert(sizeof(struct stream_locks) == 32 && _Alignof(struct stream_locks) == 8, "stream locks");
_Static_assert(offsetof(struct stream_locks, record) == 0 && offsetof(struct stream_locks, state) == 8, "unfair locks");
_Static_assert(offsetof(struct stream_locks, done_lock) == 16 && offsetof(struct stream_locks, done) == 24, "waiters");
_Static_assert(sizeof(pthread_t) == 8 && _Alignof(pthread_t) == 8, "pthread handle");
_Static_assert(sizeof(pthread_attr_t) <= 64 && _Alignof(pthread_attr_t) <= 8, "pthread attributes");
#ifdef __APPLE__
_Static_assert(sizeof(dispatch_once_t) == 8 && _Alignof(dispatch_once_t) == 8, "dispatch predicate");
_Static_assert(sizeof(dispatch_semaphore_t) == 8, "dispatch semaphore");
_Static_assert(sizeof(integer_t) == 4 && sizeof(mach_port_t) == 4, "Mach policy fields");
_Static_assert(PTHREAD_CREATE_DETACHED == 2, "Darwin detached thread");
_Static_assert(CLOCK_UPTIME_RAW == 8 && DISPATCH_TIME_FOREVER == UINT64_MAX, "stream wait");
_Static_assert(sizeof(natural_t) == 4 && sizeof(mach_msg_type_number_t) == 4, "Mach counts");
_Static_assert(THREAD_BASIC_INFO == 3 && THREAD_BASIC_INFO_COUNT == 10, "thread basic info");
_Static_assert(offsetof(thread_basic_info_data_t, policy) == 5 * sizeof(integer_t), "policy");
_Static_assert(POLICY_RR == 2 && THREAD_SCHED_RR_INFO == 11 && POLICY_RR_INFO_COUNT == 5, "round robin");
_Static_assert(offsetof(policy_rr_info_data_t, base_priority) == sizeof(integer_t), "base priority");
_Static_assert(THREAD_EXTENDED_POLICY == 1 && THREAD_EXTENDED_POLICY_COUNT == 1, "extended policy");
_Static_assert(offsetof(thread_extended_policy_data_t, timeshare) == 0, "timesharing");
_Static_assert(THREAD_PRECEDENCE_POLICY == 3 && THREAD_PRECEDENCE_POLICY_COUNT == 1, "precedence policy");
_Static_assert(offsetof(thread_precedence_policy_data_t, importance) == 0, "importance");
#else
_Static_assert(PTHREAD_CREATE_DETACHED == 1, "Linux detached thread");
_Static_assert(CLOCK_MONOTONIC == 1 && EINTR == 4, "Linux stream wait");
_Static_assert(sizeof(struct timespec) == 16 && _Alignof(struct timespec) == 8, "Linux clock");
_Static_assert(offsetof(struct timespec, tv_sec) == 0 && offsetof(struct timespec, tv_nsec) == 8 &&
               sizeof(time_t) == 8 && sizeof(long) == 8, "Linux timespec fields");
#endif
