/* No Mach thread policy on Linux. The stream test exercises priority and
 * suspension only on macOS, with actual Mach APIs. */
#include <pthread.h>
#include <stdint.h>
#include <time.h>
typedef int integer_t, mach_port_t, mach_msg_type_number_t;
typedef int *thread_info_t, *thread_policy_t;
typedef struct { int policy; } thread_basic_info_data_t;
typedef struct { int base_priority; } policy_rr_info_data_t;
typedef struct { int timeshare; } thread_extended_policy_data_t;
typedef struct { int importance; } thread_precedence_policy_data_t;
#define THREAD_BASIC_INFO_COUNT 1
#define POLICY_RR_INFO_COUNT 1
#define POLICY_RR 2
#define pthread_mach_thread_np(thread) 0
#define pthread_setname_np(name) ((void)0)
#define thread_info(...) (-1)
#define thread_policy_set(...) __builtin_trap()
#define CLOCK_UPTIME_RAW CLOCK_MONOTONIC
static inline uint64_t clock_gettime_nsec_np(clockid_t clock)
{
   struct timespec ts;
   clock_gettime(clock, &ts);
   return ts.tv_sec * UINT64_C(1000000000) + ts.tv_nsec;
}
