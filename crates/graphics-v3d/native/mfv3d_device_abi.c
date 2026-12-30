/* Native declarations for the Rust V3D device and job encoder.
 * Keep platform macros, SDK checks and printf varargs in C. */
#include "mfv3d.h"
#include "broadcom/common/v3d_device_info.h"
#include "drm-uapi/v3d_drm.h"

#include <errno.h>
#include <pthread.h>
#include <stdarg.h>
#include <stddef.h>
#include <time.h>

pthread_mutex_t pectin_v3d_probe_lock = PTHREAD_MUTEX_INITIALIZER;
pthread_mutex_t pectin_v3d_bo_lock = PTHREAD_MUTEX_INITIALIZER;
pthread_mutex_t pectin_v3d_perf_lock = PTHREAD_MUTEX_INITIALIZER;
pthread_mutex_t pectin_v3d_report_lock = PTHREAD_MUTEX_INITIALIZER;
const unsigned long pectin_v3d_get_param = DRM_IOCTL_V3D_GET_PARAM;
/* DeviceInfo in src/abi.rs reads only these fields. */
_Static_assert(sizeof(struct v3d_device_info) == 36 && _Alignof(struct v3d_device_info) == 4, "device info");
#define CHECK_INFO(field, offset, type) \
   _Static_assert(offsetof(struct v3d_device_info, field) == offset && \
                  _Generic(((struct v3d_device_info *)0)->field, type: 1, default: 0), #field)
CHECK_INFO(ver, 0, uint8_t);
CHECK_INFO(rev, 1, uint8_t);
CHECK_INFO(qpu_count, 8, int32_t);
CHECK_INFO(cle_readahead, 20, uint32_t);
#undef CHECK_INFO

int
pectin_v3d_ioctl_error(bool unsupported)
{
   errno = unsupported ? ENOTTY : EINVAL;
   return -1;
}

#if 0 /* Rust reads the verified version, revision and readahead fields. */
bool
pectin_v3d_has_draw_index(const struct v3d_device_info *info)
{
   return v3d_device_has_draw_index(info);
}

uint32_t
pectin_v3d_cle_readahead(const struct v3d_device_info *info)
{
   return info->cle_readahead;
}
#endif

#ifdef CLOCK_UPTIME_RAW
const int pectin_v3d_clock = CLOCK_UPTIME_RAW;
#else
const int pectin_v3d_clock = CLOCK_MONOTONIC;
#endif

extern void pectin_v3d_trace_append(const char *event, size_t length);

void
mf_perf_trace(const char *fmt, ...)
{
   if (!mf_perf_tracing())
      return;
   char event[160];
   va_list ap;
   va_start(ap, fmt);
   int n = vsnprintf(event, sizeof(event), fmt, ap);
   va_end(ap);
   if (n > 0)
      pectin_v3d_trace_append(event, (size_t)n < sizeof(event) ? (size_t)n : sizeof(event) - 1);
}
