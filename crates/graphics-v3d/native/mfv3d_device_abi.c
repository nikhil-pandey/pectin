/* Native declarations for the Rust V3D device and job encoder.
 * Keep platform macros, SDK checks and printf varargs in C. */
#include "mfv3d_offline.h"
#include "mfv3d_iokit.h"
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
FIELD(mf_submit_cl, bo_handles, 32);
FIELD(mf_submit_cl, bo_handle_count, 288);
FIELD(mf_submit_cl, bo_nosync_mask, 296);
FIELD(mf_submit_cl, bo_upload_bytes, 304);
FIELD(mf_submit_cl, prefer_userspace_sync, 560);
FIELD(mf_submit_tfu, coef, 28);
FIELD(mf_submit_tfu, v71_ioc, 44);
FIELD(mf_submit_tfu, bo_handles, 48);
FIELD(mf_submit_tfu, bo_pre_nosync_mask, 64);
FIELD(mf_submit_tfu, bo_post_nosync_mask, 68);
FIELD(mf_submit_csd, cfg7, 28);
FIELD(mf_submit_csd, bo_handles, 32);
FIELD(mf_submit_csd, bo_handle_count, 288);
FIELD(mf_submit_csd, bo_pre_nosync_mask, 296);
FIELD(mf_submit_csd, bo_post_nosync_mask, 304);

/* The IOKit backend and the scripted kernel use the same selectors,
 * connection fields and fault words as the driver. */
LAYOUT(mf_iokit, 184, 8);
FIELD(mf_iokit, service, 0);
FIELD(mf_iokit, conn, 4);
FIELD(mf_iokit, info, 8);
FIELD(mf_iokit, last_job_us, 144);
FIELD(mf_iokit, last_kr, 152);
FIELD(mf_iokit, last_fault, 156);
FIELD(mf_iokit, live_bos, 160);
FIELD(mf_iokit, has_v2, 164);
FIELD(mf_iokit, queued_compute, 165);
FIELD(mf_iokit, render_pending, 168);
FIELD(mf_iokit, borrowed, 172);
FIELD(mf_iokit, wait_timeout_us, 176);
_Static_assert(PECTIN_GPU_INFO == 0 && PECTIN_CREATE_BUFFER == 2 && PECTIN_RELEASE_BUFFER == 3 &&
               PECTIN_SUBMIT_TFU == 4 && PECTIN_SUBMIT_CL == 5 && PECTIN_SUBMIT_CSD == 6 &&
               PECTIN_SYNC_BUFFER == 7 && PECTIN_SUBMIT_CL2 == 12 && PECTIN_SUBMIT_TFU2 == 13 &&
               PECTIN_WAIT_SEQNO == 14 && PECTIN_QUERY_QUEUE == 15 && PECTIN_SUBMIT_CSD2 == 22,
               "queue selectors");
_Static_assert(PECTIN_JOB_CACHE_SYNC == 1 && PECTIN_JOB_SYNC_WRITTEN == 2 &&
               PECTIN_QUEUE_PAIRED == 5 && PECTIN_QUEUE_FAULT == 6 && PECTIN_QUEUE_WORDS == 7 &&
               PECTIN_FAULT_PAGE == 2 && PECTIN_FAULT_OTHER == 4, "queue flags and faults");
_Static_assert(offsetof(PectinTfuJob, iia) == 4 && offsetof(PectinTfuJob, ioa) == 20,
               "TFU addresses");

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

LAYOUT(mf_device, 64, 8);
FIELD(mf_device, devinfo, 0);
FIELD(mf_device, compiler, 8);
FIELD(mf_device, ops, 16);
FIELD(mf_device, backend, 24);
FIELD(mf_device, has_draw_index_record, 32);
FIELD(mf_device, shader_cache, 40);
FIELD(mf_device, csd_unif_bo, 48);
FIELD(mf_device, csd_shared_bo, 56);
FIELD(mf_bo, name, 36);
FIELD(mf_bo, surface_id, 68);
_Static_assert(sizeof(struct drm_v3d_get_param) == 16, "GET_PARAM");
FIELD(drm_v3d_get_param, value, 8);
LAYOUT(mf_perf_counters, 632, 8);
FIELD(mf_perf_counters, mem_hits, 40);
FIELD(mf_perf_counters, direct, 60);
FIELD(mf_perf_counters, csd_ns, 104);
FIELD(mf_perf_counters, csd_top_name, 128);
FIELD(mf_perf_counters, shadow_tfu_ns, 192);
FIELD(mf_perf_counters, mfrp_ns, 208);
FIELD(mf_perf_counters, rp_bcl_peak, 232);
FIELD(mf_perf_counters, mfws_ns, 272);
FIELD(mf_perf_counters, sync_ns, 288);
FIELD(mf_perf_counters, k_cl_submit_ns, 320);
FIELD(mf_perf_counters, k_busy, 420);
FIELD(mf_perf_counters, job_lat_ns, 424);
FIELD(mf_perf_counters, flush_calls, 436);
FIELD(mf_perf_counters, flush_top, 456);
FIELD(mf_perf_counters, jobs, 600);
FIELD(mf_perf_counters, jobs_target_px, 616);

#undef FIELD
#undef LAYOUT

_Static_assert(MF_PERF_K_CL_SUBMIT == 0 && MF_PERF_K_WAIT == 1 && MF_PERF_K_CL_SYNC == 2 &&
               MF_PERF_K_TFU == 3 && MF_PERF_K_CSD == 4 && MF_PERF_K_BUSY == 5, "kernel events");
_Static_assert(MF_RP_FINAL == 0 && MF_RP_LIST == 1 && MF_RP_RESOURCE == 2 && MF_RP_BARRIER == 3, "pass reasons");
_Static_assert(MF_LOAD_LOAD == 1 && MF_LOAD_CLEAR == 2, "job load actions");

/* Parameter IDs used by offline.rs and the last ID checked by its workload. */
_Static_assert(DRM_V3D_PARAM_V3D_HUB_IDENT3 == 3 &&
               DRM_V3D_PARAM_V3D_CORE0_IDENT0 == 4 && DRM_V3D_PARAM_V3D_CORE0_IDENT1 == 5 &&
               DRM_V3D_PARAM_SUPPORTS_TFU == 7 && DRM_V3D_PARAM_SUPPORTS_CSD == 8 &&
               DRM_V3D_PARAM_SUPPORTS_CACHE_FLUSH == 9 && DRM_V3D_PARAM_CONTEXT_RESET_COUNTER == 16,
               "offline V3D parameter IDs");

/* Rust owns stationary, process-lifetime mutexes and selects the two
 * clock identifiers directly. Check the native headers on each target. */
_Static_assert(sizeof(pthread_mutex_t) <= 64 && _Alignof(pthread_mutex_t) == 8, "mutex storage");
_Static_assert(sizeof(struct timespec) == 16 && _Alignof(struct timespec) == 8 &&
               offsetof(struct timespec, tv_sec) == 0 && offsetof(struct timespec, tv_nsec) == 8 &&
               sizeof(time_t) == 8 && sizeof(long) == 8, "clock result");
#ifdef __APPLE__
_Static_assert(CLOCK_MONOTONIC == 6 && CLOCK_UPTIME_RAW == 8, "Darwin clock IDs");
_Static_assert(sizeof(pthread_mutex_t) == 64 && offsetof(pthread_mutex_t, __sig) == 0 &&
               offsetof(pthread_mutex_t, __opaque) == 8 &&
               ((pthread_mutex_t)PTHREAD_MUTEX_INITIALIZER).__sig == 0x32aaaba7 &&
               ((pthread_mutex_t)PTHREAD_MUTEX_INITIALIZER).__opaque[0] == 0, "Darwin mutex");
#else
_Static_assert(CLOCK_MONOTONIC == 1 && PTHREAD_MUTEX_DEFAULT == 0, "Linux clock and mutex");
#endif
_Static_assert(ENOTTY == 25 && EINVAL == 22, "ioctl error numbers");

const unsigned long pectin_v3d_get_param = DRM_IOCTL_V3D_GET_PARAM;
/* DeviceInfo in src/abi.rs reads only these fields. */
_Static_assert(sizeof(struct v3d_device_info) == 36 && _Alignof(struct v3d_device_info) == 4, "device info");
#define CHECK_INFO(field, offset, type) \
   _Static_assert(offsetof(struct v3d_device_info, field) == offset && \
                  _Generic(((struct v3d_device_info *)0)->field, type: 1, default: 0), #field)
CHECK_INFO(ver, 0, uint8_t);
CHECK_INFO(rev, 1, uint8_t);
CHECK_INFO(vpm_size, 4, int32_t);
CHECK_INFO(qpu_count, 8, int32_t);
CHECK_INFO(clipper_xy_granularity, 16, float);
CHECK_INFO(cle_readahead, 20, uint32_t);
#undef CHECK_INFO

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
