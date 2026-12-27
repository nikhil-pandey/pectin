/* Native declarations for the Rust V3D device and job encoder.
 * Keep platform macros, Mesa's inline helper and printf varargs in C. */
#include "mfv3d.h"
#include "grid.h"
#include "broadcom/common/v3d_device_info.h"
#include "drm-uapi/v3d_drm.h"

#include <errno.h>
#include <pthread.h>
#include <stdarg.h>
#include <time.h>

pthread_mutex_t pectin_v3d_probe_lock = PTHREAD_MUTEX_INITIALIZER;
pthread_mutex_t pectin_v3d_bo_lock = PTHREAD_MUTEX_INITIALIZER;
pthread_mutex_t pectin_v3d_perf_lock = PTHREAD_MUTEX_INITIALIZER;
const unsigned long pectin_v3d_get_param = DRM_IOCTL_V3D_GET_PARAM;
const size_t pectin_v3d_info_size = sizeof(struct v3d_device_info);

int
pectin_v3d_ioctl_error(bool unsupported)
{
   errno = unsupported ? ENOTTY : EINVAL;
   return -1;
}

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

/* Same inline grid calculation as Metal. The render list permits 255 supertiles. */
PectinGrid
pectin_v3d_supertile_grid(uint32_t x, uint32_t y)
{
   return pectin_grid(x, y, 255);
}
