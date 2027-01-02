/* Native declarations for the Rust V3D device and job encoder.
 * Keep platform macros, SDK checks and printf varargs in C. */
#include "mfv3d_offline.h"
#include "broadcom/common/v3d_device_info.h"
#include "drm-uapi/v3d_drm.h"

#include <errno.h>
#include <pthread.h>
#include <stdarg.h>
#include <stddef.h>
#include <time.h>

/* Match crates/graphics-v3d/src/offline_ffi.rs. Job records are opaque here. */
#define LAYOUT(type, bytes, alignment) \
   _Static_assert(sizeof(struct type) == bytes && _Alignof(struct type) == alignment, #type)
#define FIELD(type, field, offset) \
   _Static_assert(offsetof(struct type, field) == offset, #type "." #field)

LAYOUT(mf_bo, 72, 8);
FIELD(mf_bo, handle, 0);
FIELD(mf_bo, offset, 4);
FIELD(mf_bo, size, 8);
FIELD(mf_bo, map, 16);
FIELD(mf_bo, no_sync, 24);
LAYOUT(mf_submit_cl, 568, 8);
LAYOUT(mf_submit_tfu, 72, 4);
LAYOUT(mf_submit_csd, 312, 8);
LAYOUT(mf_offline, 1957928, 8);
FIELD(mf_offline, next_va, 0);
FIELD(mf_offline, last_handle, 4);
FIELD(mf_offline, bos, 8);
FIELD(mf_offline, bo_count, 8200);
FIELD(mf_offline, cl, 8208);
FIELD(mf_offline, cl_count, 1171472);
FIELD(mf_offline, tfu, 1171476);
FIELD(mf_offline, tfu_count, 1318932);
FIELD(mf_offline, csd, 1318936);
FIELD(mf_offline, csd_count, 1957912);
FIELD(mf_offline, core_ident0, 1957916);
FIELD(mf_offline, core_ident1, 1957920);
FIELD(mf_offline, hub_ident3, 1957924);
LAYOUT(mf_backend_ops, 72, 8);
FIELD(mf_backend_ops, bo_alloc, 0);
FIELD(mf_backend_ops, bo_alloc_ex, 8);
FIELD(mf_backend_ops, bo_free, 16);
FIELD(mf_backend_ops, bo_sync, 24);
FIELD(mf_backend_ops, submit_cl, 32);
FIELD(mf_backend_ops, submit_tfu, 40);
FIELD(mf_backend_ops, submit_csd, 48);
FIELD(mf_backend_ops, wait_idle, 56);
FIELD(mf_backend_ops, get_param, 64);

#undef FIELD
#undef LAYOUT

/* Parameter IDs used by offline.rs and the last ID checked by its workload. */
_Static_assert(DRM_V3D_PARAM_V3D_HUB_IDENT3 == 3 &&
               DRM_V3D_PARAM_V3D_CORE0_IDENT0 == 4 && DRM_V3D_PARAM_V3D_CORE0_IDENT1 == 5 &&
               DRM_V3D_PARAM_SUPPORTS_TFU == 7 && DRM_V3D_PARAM_SUPPORTS_CSD == 8 &&
               DRM_V3D_PARAM_SUPPORTS_CACHE_FLUSH == 9 && DRM_V3D_PARAM_CONTEXT_RESET_COUNTER == 16,
               "offline V3D parameter IDs");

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
