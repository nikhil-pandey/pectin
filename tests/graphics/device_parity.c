/* Compare the original and ported device against the same Mesa probe and BO callbacks. */
#include "device_mesa.h"
#include "mfv3d_offline.h"
#include "broadcom/common/v3d_device_info.h"
#include "drm-uapi/v3d_drm.h"
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stddef.h>
#include <string.h>

extern int pectin_drm_ioctl(int, unsigned long, void *);
extern void mfcs_perf_scanout(uint64_t, int, int, int, int, int, int, int, int);

#define FIELD(type, field, offset) \
   _Static_assert(offsetof(struct type, field) == offset, #type "." #field)
_Static_assert(sizeof(struct mf_device) == 64 && _Alignof(struct mf_device) == 8, "device");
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
FIELD(v3d_device_info, ver, 0);
_Static_assert(sizeof(struct drm_v3d_get_param) == 16, "GET_PARAM");
FIELD(drm_v3d_get_param, value, 8);
_Static_assert(sizeof(struct mf_perf_counters) == 632 && _Alignof(struct mf_perf_counters) == 8, "counters");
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

#define REFERENCE(fn) extern __typeof__(fn) reference_##fn
REFERENCE(pectin_drm_ioctl);
REFERENCE(mf_device_init);
REFERENCE(mf_device_finish);
REFERENCE(mf_bo_create);
REFERENCE(mf_bo_create_ex);
REFERENCE(mf_bo_destroy);
REFERENCE(mf_perf_now_ns);
REFERENCE(mf_perf_trace_take);
REFERENCE(mf_perf_take_reset);
REFERENCE(mf_perf_tracing);

struct api {
   __typeof__(mf_device_init) *init;
   __typeof__(mf_device_finish) *finish;
   __typeof__(mf_bo_create) *create;
   __typeof__(mf_bo_create_ex) *create_ex;
   __typeof__(mf_bo_destroy) *destroy;
};

static struct mf_offline gpu;

static void device(const struct api *api)
{
   struct mf_device dev;
   struct mf_backend_ops ops = mf_offline_ops;
   mf_offline_init(&gpu);
   compiler_state = (struct compiler_state){0};
   ops.get_param = NULL;
   errno = 0;
   assert(!api->init(&dev, &ops, &gpu) && !dev.devinfo && errno == ENOTTY);
   ops = mf_offline_ops;
   /* Mesa accepts V3D 4.2, while this device requires 7.1. */
   gpu.core_ident0 = 4u << 24;
   gpu.core_ident1 = 2;
   assert(!api->init(&dev, &ops, &gpu) && !dev.devinfo && !compiler_state.refs);
   mf_offline_init(&gpu);
   compiler_state.reject = true;
   assert(!api->init(&dev, &ops, &gpu) && dev.devinfo && !dev.compiler);
   assert(compiler_state.refs == 1 && compiler_state.inits == 1);
   api->finish(&dev);
   assert(!compiler_state.refs && !compiler_state.frees && compiler_state.cache_frees == 1);
   for (unsigned rev = 7; rev <= 10; ++rev) {
      compiler_state = (struct compiler_state){0};
      gpu.hub_ident3 = rev << 8;
      assert(api->init(&dev, &ops, &gpu));
      assert(dev.ops == &ops && dev.backend == &gpu && dev.devinfo == compiler_state.info);
      assert(dev.devinfo->rev == rev && dev.devinfo->qpu_count == 16 && dev.devinfo->vpm_size == 16384);
      assert(dev.has_draw_index_record == (rev >= 10) && dev.compiler);
      struct mf_bo *bo = api->create(&dev, 4097, "a buffer with an intentionally long name");
      assert(bo && bo->map && bo->size == 8192 && strlen(bo->name) == 31);
      api->destroy(&dev, bo);
      api->destroy(&dev, NULL);
      bo = api->create_ex(&dev, UINT32_MAX, NULL, false);
      assert(bo && !bo->size && !bo->map && bo->no_sync);
      api->destroy(&dev, bo);
      gpu.bo_count = MF_OFFLINE_MAX_BOS;
      assert(!api->create(&dev, 1, NULL));
      gpu.bo_count = 0;
      dev.csd_shared_bo = api->create_ex(&dev, 1, NULL, false);
      assert(dev.csd_shared_bo && !dev.csd_shared_bo->map);
      /* Use a separate immutable table for the legacy backend. */
      struct mf_backend_ops legacy = ops;
      legacy.bo_alloc_ex = NULL;
      dev.ops = &legacy;
      dev.csd_unif_bo = api->create_ex(&dev, 4096, "legacy", false);
      assert(dev.csd_unif_bo && dev.csd_unif_bo->map);
      api->finish(&dev);
      unsigned char zero[sizeof(dev)] = {0};
      assert(!memcmp(&dev, zero, sizeof(dev)) && !gpu.bo_count);
      assert(!compiler_state.refs && compiler_state.frees == 1 && compiler_state.cache_frees == 1);
   }
}

#define BOTH(fn, ...) do { REFERENCE(fn); reference_##fn(__VA_ARGS__); fn(__VA_ARGS__); } while (0)

static void *worker(void *opaque)
{
   struct mf_device *dev = opaque;
   for (unsigned i = 0; i < 512; ++i) {
      struct mf_bo *bo = mf_bo_create_ex(dev, i + 1, "parallel", false);
      assert(bo && bo->size == 4096);
      BOTH(mf_perf_record_shadow_hit);
      mf_bo_destroy(dev, bo);
   }
   return NULL;
}

static void compare_trace(size_t cap)
{
   char a[8192] = {0}, b[8192] = {0};
   size_t n = reference_mf_perf_trace_take(cap ? a : NULL, cap);
   assert(mf_perf_trace_take(cap ? b : NULL, cap) == n);
   assert(!memcmp(a, b, sizeof(a)));
}

static void counters(void)
{
   struct mf_device dev = {.ops = &mf_offline_ops, .backend = &gpu};
   pthread_t threads[4];
   for (unsigned i = 0; i < 4; ++i)
      assert(!pthread_create(&threads[i], NULL, worker, &dev));
   for (unsigned i = 0; i < 4; ++i)
      assert(!pthread_join(threads[i], NULL));
   assert(!gpu.bo_count);
   BOTH(mf_perf_trace, "disabled");
   BOTH(mf_perf_set_tracing, true);
   assert(mf_perf_tracing() && reference_mf_perf_tracing());
   BOTH(mf_perf_record_setup, UINT64_MAX, 27);
   BOTH(mf_perf_record_setup, 3, 9);
   BOTH(mf_perf_record_compile, 42, 2, true, false, false, false);
   BOTH(mf_perf_record_compile, 11, 12, false, false, true, true);
   BOTH(mf_perf_record_compile, 0, 42, true, true, true, false);
   BOTH(mfcs_perf_scanout, 8, -1, 3, 0, 1, 0, 1, 0, -1);
   BOTH(mfcs_perf_scanout, 9, 0, 0, -2, 0, 1, 1, 1, 0);
   BOTH(mf_perf_record_csd, 9000, "0123456789012345678901234567890123456789012345678901234567890123456789");
   BOTH(mf_perf_record_csd, 9000, "tie");
   BOTH(mf_perf_record_csd, 10000, NULL);
   BOTH(mf_perf_record_shadow_tfu, 12999);
   BOTH(mf_perf_record_shadow_miss);
   uint8_t bytes[100];
   struct mf_bo bo = {.surface_id = 1};
   struct mf_job job = {.perf_st_emit = 2, .perf_st_grid = 4};
   job.rt[0].surf.bo = &bo;
   job.bcl.base = job.indirect.base = job.rcl.base = bytes;
   job.bcl.next = bytes + 16;
   job.indirect.next = bytes + 32;
   job.rcl.next = bytes + 64;
   for (unsigned i = 0; i < 4; ++i) {
      job.perf_st_emit = i + 1;
      BOTH(mf_perf_record_mfrp, i + 1, &job, i, i);
      BOTH(mf_perf_record_job, i + 5, i, i);
   }
   job.failed = true;
   BOTH(mf_perf_record_mfrp, 42, &job, MF_RP_LIST, 1);
   BOTH(mf_perf_record_mfrp, 43, NULL, MF_RP_FINAL, 2);
   BOTH(mf_perf_record_mfws, 101);
   BOTH(mf_perf_record_sync, 112, 113, 114, UINT32_MAX, 7);
   BOTH(mf_perf_record_sync, 1, 2, 3, 4, 5);
   for (unsigned i = 0; i <= MF_PERF_K_BUSY; ++i)
      BOTH(mf_perf_record_kcall, i, i + 11, i + 22);
   BOTH(mf_perf_record_job_latency, 137);
   for (unsigned i = 0; i <= 9; ++i)
      BOTH(mf_perf_record_flush, i, 1000 * i, i > 0);
   BOTH(mf_perf_record_flush, 4, 7777, true);
   struct mf_perf_counters a, b;
   reference_mf_perf_take_reset(&a);
   mf_perf_take_reset(&b);
   assert(a.shadow_hits == 2048 && !memcmp(&a, &b, sizeof(a)));
   BOTH(mf_perf_take_reset, NULL);
   reference_mf_perf_take_reset(&a);
   mf_perf_take_reset(&b);
   assert(!memcmp(&a, &b, sizeof(a)));
   compare_trace(8192);
   for (unsigned i = 0; i < 100; ++i)
      BOTH(mf_perf_trace, "%0200u", i);
   compare_trace(8192);
   BOTH(mf_perf_trace, "%c%c%c", 'A', 0, 'B');
   compare_trace(3);
   BOTH(mf_perf_trace, "discard");
   compare_trace(0);
   compare_trace(1);
   BOTH(mf_perf_set_tracing, false);
}

/* Multiple callers may enter through independent compiler and compositor locks.
 * Stop at 4.2 so this test touches neither shared compiler mocks nor a real GPU. */
static _Thread_local struct mf_offline probe_backend;
static _Thread_local unsigned queries;
static atomic_uint ready;

static bool check_backend(void *ctx, uint32_t param, uint64_t *value)
{
   assert(ctx == &probe_backend);
   ++queries;
   sched_yield();
   return mf_offline_ops.get_param(ctx, param, value);
}

static void *probe_worker(void *unused)
{
   (void)unused;
   struct mf_backend_ops ops = mf_offline_ops;
   ops.get_param = check_backend;
   mf_offline_init(&probe_backend);
   probe_backend.core_ident0 = 4u << 24;
   probe_backend.core_ident1 = 2;
   atomic_fetch_add(&ready, 1);
   while (atomic_load(&ready) < 4)
      sched_yield();
   for (unsigned i = 0; i < 256; ++i) {
      struct mf_device dev;
      queries = 0;
      assert(!mf_device_init(&dev, &ops, &probe_backend));
      assert(!dev.devinfo && queries >= 2);
   }
   return NULL;
}

int main(void)
{
   pthread_t probes[4];
   for (unsigned i = 0; i < 4; ++i)
      assert(!pthread_create(&probes[i], NULL, probe_worker, NULL));
   for (unsigned i = 0; i < 4; ++i)
      assert(!pthread_join(probes[i], NULL));
   const struct api original = {reference_mf_device_init, reference_mf_device_finish,
      reference_mf_bo_create, reference_mf_bo_create_ex, reference_mf_bo_destroy};
   const struct api port = {mf_device_init, mf_device_finish, mf_bo_create, mf_bo_create_ex, mf_bo_destroy};
   device(&original);
   device(&port);
   assert(reference_pectin_drm_ioctl(-1, DRM_IOCTL_V3D_GET_PARAM, NULL) == -1 && errno == ENOTTY);
   assert(pectin_drm_ioctl(-1, DRM_IOCTL_V3D_GET_PARAM, NULL) == -1 && errno == ENOTTY);
   uint64_t before = reference_mf_perf_now_ns();
   uint64_t now = mf_perf_now_ns();
   assert(before <= now && now <= reference_mf_perf_now_ns());
   counters();
   puts("V3D device probes, BO lifetimes, frame counters and trace bytes match");
   return 0;
}
