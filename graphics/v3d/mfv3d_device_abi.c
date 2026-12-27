/* Native declarations for crates/graphics-v3d/src/device_ffi.rs.
 * Keep platform macros, Mesa's inline helper and printf varargs in C. */
#include "mfv3d.h"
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

/* Keep the native job layout with the encoder until it is ported. */
struct pectin_v3d_pass {
   uint32_t bcl, indirect, rcl, emit, grid;
   bool valid, has_surface;
};

void
pectin_v3d_read_pass(const struct mf_job *job, bool queued, struct pectin_v3d_pass *pass)
{
   if (queued && job->rt[0].surf.bo)
      pass->has_surface = job->rt[0].surf.bo->surface_id != 0;
   if (job->failed)
      return;
   pass->valid = true;
   pass->bcl = (uintptr_t)job->bcl.next - (uintptr_t)job->bcl.base;
   pass->indirect = (uintptr_t)job->indirect.next - (uintptr_t)job->indirect.base;
   pass->rcl = (uintptr_t)job->rcl.next - (uintptr_t)job->rcl.base;
   pass->emit = job->perf_st_emit;
   pass->grid = job->perf_st_grid;
}
