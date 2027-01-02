/* No Mach thread policy on Linux. The stream test exercises priority and
 * suspension only on macOS, with actual Mach APIs. */
#include <pthread.h>
#include <stdint.h>
#include <time.h>
typedef int integer_t, mach_port_t;
#define pthread_mach_thread_np(thread) 0
#define thread_info(...) (-1)
#define thread_policy_set(...) __builtin_trap()
#define CLOCK_UPTIME_RAW CLOCK_MONOTONIC
static inline uint64_t clock_gettime_nsec_np(clockid_t clock)
{
   struct timespec ts;
   clock_gettime(clock, &ts);
   return ts.tv_sec * UINT64_C(1000000000) + ts.tv_nsec;
}
