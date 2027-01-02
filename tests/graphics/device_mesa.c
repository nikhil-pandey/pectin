/* Keep the pinned Mesa probe and the native job sizing helpers. */
#include "mfv3d.h"
#include "common/v3d_device_info.c"
#include <time.h>

_Static_assert(ENOTTY == 25, "unsupported device request");
#ifdef __APPLE__
_Static_assert(CLOCK_UPTIME_RAW == 8, "Darwin uptime clock");
#else
_Static_assert(CLOCK_MONOTONIC == 1 && sizeof(struct timespec) == 16, "Linux monotonic clock");
#endif

#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#define MIN2(a, b) ((a) < (b) ? (a) : (b))
#include "common/job_sizing.h"
