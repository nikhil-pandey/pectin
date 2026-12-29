/* Native storage and ABI adapters for crates/tools-gpu-test. The signal
 * probe must handle both the fault and siglongjmp inside this C frame. */
#include "mfv3d.h"
#include "mfv3d_iokit.h"
#include "mfv3d_offline.h"

#include <IOKit/IOKitLib.h>
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "broadcom/common/v3d_device_info.h"
#include "broadcom/common/v3d_tiling.h"
#include "pipe/p_state.h"
#include "util/ralloc.h"

extern int pectin_gpu_main(int argc, const char *const *argv);
extern void *pectin_gpu_watchdog(void *);

uint64_t
pectin_gpu_now_ns(void)
{
   return clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
}

_Noreturn void
pectin_gpu_timeout(const char *phase, uint32_t timeout_ms)
{
   fprintf(stdout,
           "TIMEOUT  %s: no answer from the kernel within %u ms.\n"
           "         The kernel aborts a stuck job on its own (~0.5 s per CL phase) and resets\n"
           "         V3D; check the UART log for \"[pectin:gpu] ... timeout\" and\n"
           "         \"reset after fault: ok\". Exiting.\n", phase, timeout_ms);
   fflush(stdout);
   _exit(3);
}

/* Every CPU access to BO memory in this tool and in libmfv3d (memset/memcpy,
 * CL packing, shader upload, the validator's reads, Mesa's NEON tiler, the
 * readback compare) needs BOs mapped as Normal memory. If the kernel mapped
 * them as Device/uncached, those accesses take alignment faults. Probe one BO
 * the same way under SIGBUS/SIGSEGV guards and report instead of crashing. */
static sigjmp_buf g_probe_jmp;

static void
probe_fault(int sig)
{
   siglongjmp(g_probe_jmp, sig);
}

static bool
probe_bo_memory(struct mf_device *dev)
{
   struct mf_bo *bo = mf_bo_create(dev, 8192, "probe");
   if (!bo) {
      printf("FAIL     cannot allocate a probe BO\n");
      return false;
   }
   struct sigaction sa, old_bus, old_segv;
   memset(&sa, 0, sizeof(sa));
   sa.sa_handler = probe_fault;
   sigaction(SIGBUS, &sa, &old_bus);
   sigaction(SIGSEGV, &sa, &old_segv);
   volatile int step = 0;
   int sig = sigsetjmp(g_probe_jmp, 1);
   bool ok = false;
   if (sig == 0) {
      uint8_t *m = bo->map;
      uint8_t tmp[300];
      step = 1; memset(m, 0, bo->size);                 /* DC ZVA path */
      step = 2; memset(m + 3, 0x5a, 251);               /* unaligned stores */
      step = 3; for (int i = 0; i < 300; i++) tmp[i] = (uint8_t)i;
      memcpy(m + 1, tmp, sizeof(tmp));                  /* unaligned SIMD copy */
      step = 4; memcpy(tmp, m + 5, 200);                /* unaligned SIMD read */
      ok = tmp[0] == 4 && tmp[199] == 203;
      if (!ok)
         printf("FAIL     BO probe: read back wrong data\n");
   } else {
      static const char *what[] = { "", "memset (DC ZVA)", "unaligned store", "memcpy into BO",
                                    "memcpy from BO" };
      printf("FAIL     BO probe: %s faulted with signal %d. The kernel mapped BO memory as\n"
             "         Device/uncached instead of Normal cacheable (kIOMapCopybackCache);\n"
             "         libmfv3d cannot run on such mappings. Not submitting anything.\n",
             what[step], sig);
   }
   sigaction(SIGBUS, &old_bus, NULL);
   sigaction(SIGSEGV, &old_segv, NULL);
   if (ok)
      printf("bo map:  probe ok (memset/memcpy/unaligned access on a mapped BO), BO 0x%08x\n",
             bo->offset);
   if (sig == 0)
      mf_bo_destroy(dev, bo);
   return ok;
}

int
main(int argc, char **argv)
{
   setvbuf(stdout, NULL, _IOLBF, 0);
   return pectin_gpu_main(argc, (const char *const *)argv);
}

void
pectin_gpu_usage(const char *name)
{
   fprintf(stderr, "usage: %s [--offline] [--timeout-ms N] [--air FILE] [--dump DIR]\n", name);
}

/* Keep backend and Mesa-private layouts on this side of the ABI. The device
 * is the first member so mfv3d can use the same pointer directly. */
struct gpu_context {
   struct mf_device device;
   struct mf_iokit kio;
   struct mf_offline off;
};

struct mf_device *
pectin_gpu_open(bool offline, FILE **log)
{
   *log = stdout;
   pthread_t wd;
   pthread_create(&wd, NULL, pectin_gpu_watchdog, NULL);

   struct gpu_context *ctx = calloc(1, sizeof(*ctx));
   if (!ctx)
      return NULL;
   struct mf_device *dev = &ctx->device;
   struct mf_iokit *kio = &ctx->kio;
   if (offline) {
      mf_offline_init(&ctx->off);
      if (!mf_device_init(dev, &mf_offline_ops, &ctx->off))
         goto fail;
   } else {
      if (!mf_iokit_open(kio, stdout))
         goto fail;
      const PectinGpuInfo *info = &kio->info;
      printf("device:  hub_ident0=0x%08x ver=%u iprev=%u qpus=%u va_width=%u v3d=%u MHz temp=%u.%u C "
             "self_test=%u csd_self_test=%u jobs: cl=%llu tfu=%llu\n",
             info->hub_ident0, info->ver, info->iprev, info->total_qpus,
             info->va_width, info->v3d_cur_hz / 1000000, info->temp_millic / 1000,
             (info->temp_millic % 1000) / 100, info->self_test_pass,
             info->csd_self_test_pass, (unsigned long long)info->cl_jobs,
             (unsigned long long)info->tfu_jobs);
      if (!mf_device_init(dev, &mf_iokit_ops, kio)) {
         printf("FAIL     device init: not a V3D 7.1 (core_ident0=0x%08x core_ident1=0x%08x)\n",
                info->core_ident0, info->core_ident1);
         mf_iokit_close(kio);
         goto fail;
      }
   }
   printf("device:  V3D %u.%u rev %u, %d QPUs, VPM %d bytes, draw-index record: %s\n",
          dev->devinfo->ver / 10, dev->devinfo->ver % 10, dev->devinfo->rev, dev->devinfo->qpu_count,
          dev->devinfo->vpm_size, dev->has_draw_index_record ? "yes" : "no");
   if (probe_bo_memory(dev))
      return dev;
   mf_device_finish(dev);
   mf_iokit_close(kio);
fail:
   free(ctx);
   return NULL;
}

uint64_t
pectin_gpu_kernel_us(struct gpu_context *ctx)
{
   return ctx->kio.last_job_us;
}

uint32_t
pectin_gpu_last_error(struct gpu_context *ctx)
{
   return ctx->kio.last_kr;
}

void
pectin_gpu_close(struct gpu_context *ctx, bool counters)
{
   struct mf_iokit *kio = &ctx->kio;
   mf_device_finish(&ctx->device);
   if (counters) {
      PectinGpuInfo after;
      size_t sz = sizeof(after);
      if (IOConnectCallStructMethod(kio->conn, 0, NULL, 0, &after, &sz) == KERN_SUCCESS)
         printf("\nkernel job counters: cl %llu -> %llu, tfu %llu -> %llu; BOs still held: %u\n",
                (unsigned long long)kio->info.cl_jobs, (unsigned long long)after.cl_jobs,
                (unsigned long long)kio->info.tfu_jobs, (unsigned long long)after.tfu_jobs,
                kio->live_bos);
   }
   if (kio->conn)
      mf_iokit_close(kio);
   free(ctx);
}

/* Match the shared Rust V3D records in job.rs and abi.rs. */
_Static_assert(sizeof(struct mf_surface) == 40 && _Alignof(struct mf_surface) == 8 &&
               offsetof(struct mf_surface, bo) == 0 && offsetof(struct mf_surface, offset) == 8 &&
               offsetof(struct mf_surface, width) == 12 && offsetof(struct mf_surface, height) == 16 &&
               offsetof(struct mf_surface, stride) == 20 && offsetof(struct mf_surface, padded_height_ub) == 24 &&
               offsetof(struct mf_surface, tiling) == 28 && offsetof(struct mf_surface, format) == 32 &&
               offsetof(struct mf_surface, levels) == 36, "mf_surface ABI");
_Static_assert(sizeof(struct mf_submit_tfu) == 72 && _Alignof(struct mf_submit_tfu) == 4 &&
               offsetof(struct mf_submit_tfu, icfg) == 0 && offsetof(struct mf_submit_tfu, iis) == 8 &&
               offsetof(struct mf_submit_tfu, ios) == 24 && offsetof(struct mf_submit_tfu, v71_ioc) == 44,
               "mf_submit_tfu ABI");
_Static_assert(MF_FORMAT_BGRA8_UNORM == 0 && MF_FORMAT_D32F == 5 && MF_FORMAT_D24S8 == 6 &&
               MF_TILING_UIF_XOR == 2, "surface constants");

void
pectin_gpu_tile(const struct mf_surface *uif, uint32_t *linear, bool store)
{
   const enum v3d_tiling_mode mode =
      uif->tiling == MF_TILING_UIF_XOR ? V3D_TILING_UIF_XOR : V3D_TILING_UIF_NO_XOR;
   const struct pipe_box box = { .width = uif->width, .height = uif->height, .depth = 1 };
   if (store)
      v3d_store_tiled_image(uif->bo->map, uif->stride, linear, uif->width * 4,
                            mode, 4, uif->padded_height_ub * 8, &box);
   else
      v3d_load_tiled_image(linear, uif->width * 4, uif->bo->map, uif->stride,
                           mode, 4, uif->padded_height_ub * 8, &box);
}

#if 0 /* The Rust diagnostic owns compilation, command storage and draw setup. */
struct mf_render_pipeline *
pectin_gpu_compile(struct mf_device *dev, struct nir_shader *vs, struct nir_shader *fs,
                   const uint8_t components[2], bool use_3d, bool depth_only, uint32_t mask, uint32_t counts[3])
{
   struct mf_render_pipeline *pipe = malloc(sizeof(*pipe));
   if (!pipe) {
      ralloc_free(vs);
      ralloc_free(fs);
      return NULL;
   }
   bool ok = use_3d ? mf_pipeline_compile_3d(dev, vs, fs, 2, components, false, false,
                                            depth_only, mask, pipe, stdout)
                    : mf_pipeline_compile(dev, vs, fs, 2, components, false, false, pipe, stdout);
   if (!ok) {
      free(pipe);
      return NULL;
   }
   counts[0] = pipe->cs.qpu_count;
   counts[1] = pipe->vs.qpu_count;
   counts[2] = pipe->fs.qpu_count;
   return pipe;
}

void
pectin_gpu_pipeline_destroy(struct mf_device *dev, struct mf_render_pipeline *pipe)
{
   mf_pipeline_destroy(dev, pipe);
   free(pipe);
}

struct gpu_job {
   struct mf_job job;
   struct mf_submit_cl submit;
   struct mf_draw draw;
};

struct gpu_job *
pectin_gpu_begin(struct mf_device *dev, const struct mf_surface *color, const float *clear,
                 const struct mf_surface *depth, uint32_t format, bool store)
{
   struct gpu_job *pass = calloc(1, sizeof(*pass));
   if (!pass)
      return NULL;
   bool ok;
   if (color) {
      enum mf_load_action load = clear ? MF_LOAD_CLEAR : MF_LOAD_LOAD;
      ok = mf_job_begin(dev, &pass->job, color, load, clear);
      if (ok && format)
         mf_job_set_zs(&pass->job, depth, format, load, store, 1.0f, 0);
   } else {
      ok = mf_job_begin_depth_only(dev, &pass->job, NULL, depth, MF_LOAD_CLEAR, store, 1.0f, 0);
   }
   if (!ok) {
      mf_job_destroy(&pass->job);
      free(pass);
      return NULL;
   }
   return pass;
}

void
pectin_gpu_draw_init(struct gpu_job *pass, const struct mf_render_pipeline *pipeline, struct mf_bo *vb,
                     uint32_t stride, uint32_t offset, uint32_t first, uint32_t count,
                     uint32_t width, uint32_t height)
{
   pass->draw = (struct mf_draw){
      .pipeline = pipeline, .vb = { .bo = vb, .stride = stride }, .attr_offsets = { 0, offset },
      .first_vertex = first, .vertex_count = count, .vp_w = width, .vp_h = height,
   };
}

void
pectin_gpu_draw_texture(struct gpu_job *pass, const struct mf_surface *texture, bool linear, struct mf_bo *ubo)
{
   pass->draw.num_textures = 1;
   pass->draw.textures[0].surface = texture;
   pass->draw.textures[0].linear_filter = linear;
   pass->draw.textures[0].clamp_to_edge = true;
   pass->draw.ubo_bo[1] = ubo;
}

void
pectin_gpu_draw_index(struct gpu_job *pass, struct mf_bo *index, uint32_t size, bool wide, int32_t base, bool ccw)
{
   pass->draw.cull_mode = MF_CULL_BACK;
   pass->draw.front_ccw = ccw;
   pass->draw.index_bo = index;
   pass->draw.index_buffer_size = size;
   pass->draw.index_type = wide ? MF_INDEX_U32 : MF_INDEX_U16;
   pass->draw.base_vertex = base;
}

void
pectin_gpu_draw_depth(struct gpu_job *pass, bool write, bool always)
{
   pass->draw.depth_enable = true;
   pass->draw.depth_write = write;
   pass->draw.depth_func = always ? MF_COMPARE_ALWAYS : MF_COMPARE_LESS;
}

void
pectin_gpu_draw_stencil(struct gpu_job *pass, bool replace, uint8_t reference)
{
   pass->draw.stencil_enable = true;
   pass->draw.stencil_front = (struct mf_stencil_face){
      .func = replace ? MF_COMPARE_ALWAYS : MF_COMPARE_EQUAL,
      .fail_op = MF_STENCIL_KEEP, .depth_fail_op = MF_STENCIL_KEEP,
      .pass_op = replace ? MF_STENCIL_REPLACE : MF_STENCIL_KEEP,
      .compare_mask = 0xff, .write_mask = replace ? 0xff : 0, .ref = reference,
   };
}

bool
pectin_gpu_draw(struct gpu_job *pass)
{
   return mf_job_draw(&pass->job, &pass->draw);
}

bool
pectin_gpu_validate(struct gpu_job *pass, const char *name, const char *dir)
{
   struct mf_job *job = &pass->job;
   if (!mf_job_end(job, &pass->submit))
      return false;
   struct mf_cl_stats st;
   uint32_t errors = mf_validate_submit(job->dev, &pass->submit, job->bos, job->bo_count, &st, stdout);
   printf("         %s encoded: BCL %u packets, RCL %u, tile list %u, %u draw(s), %u supertiles, "
          "%u BOs; validation %u error(s)\n",
          name, st.bcl_packets, st.rcl_packets, st.gtl_packets, st.draws, st.supertiles,
          job->bo_count, errors);
   if (dir) {
      char path[1024];
      snprintf(path, sizeof(path), "%s/%s.clif", dir, name);
      FILE *f = fopen(path, "w");
      if (f) {
         mf_clif_dump(job->dev, &pass->submit, job->bos, job->bo_count, f, true);
         fclose(f);
      }
   }
   return errors == 0;
}

bool
pectin_gpu_submit(struct gpu_job *pass)
{
   struct mf_device *dev = pass->job.dev;
   return dev->ops->submit_cl(dev->backend, &pass->submit);
}

const uint32_t *
pectin_gpu_tiles(struct gpu_job *pass, bool state, uint32_t *offset, uint32_t *size)
{
   const struct mf_bo *bo = state ? pass->job.tile_state : pass->job.tile_alloc;
   if (!bo || !bo->map)
      return NULL;
   *offset = bo->offset;
   *size = bo->size;
   return bo->map;
}

void
pectin_gpu_destroy(struct gpu_job *pass)
{
   mf_job_destroy(&pass->job);
   free(pass);
}

struct mf_compute_pipeline *
pectin_gpu_compute_compile(struct mf_device *dev, struct nir_shader *shader, uint32_t *shared)
{
   struct mf_compute_pipeline *pipe = malloc(sizeof(*pipe));
   if (!pipe) {
      ralloc_free(shader);
      return NULL;
   }
   if (!mf_compute_compile(dev, shader, 0, pipe, stdout)) {
      free(pipe);
      return NULL;
   }
   *shared = pipe->shared_size;
   return pipe;
}

bool
pectin_gpu_dispatch(struct mf_device *dev, struct mf_compute_pipeline *pipe, uint32_t groups,
                    struct mf_bo *a, struct mf_bo *b, struct mf_bo *c, struct mf_bo *uniform)
{
   struct mf_compute_dispatch dispatch = {
      .pipeline = pipe, .wg_x = groups, .wg_y = 1, .wg_z = 1,
      .ssbo_bo = { a, b, c }, .ubo_bo = { [1] = uniform }, .ubo_size = { [1] = uniform ? 16 : 0 },
   };
   return mf_compute_run(dev, &dispatch);
}

void
pectin_gpu_compute_destroy(struct mf_device *dev, struct mf_compute_pipeline *pipe)
{
   mf_compute_destroy(dev, pipe);
   free(pipe);
}
#endif

/* The native decoder consumes borrowed, fully encoded records. */
bool
pectin_gpu_validate(const struct mf_job *job, const struct mf_submit_cl *submit,
                    const char *name, const char *dir)
{
   struct mf_cl_stats st;
   uint32_t errors = mf_validate_submit(job->dev, submit, job->bos, job->bo_count, &st, stdout);
   printf("         %s encoded: BCL %u packets, RCL %u, tile list %u, %u draw(s), %u supertiles, "
          "%u BOs; validation %u error(s)\n",
          name, st.bcl_packets, st.rcl_packets, st.gtl_packets, st.draws, st.supertiles,
          job->bo_count, errors);
   if (dir) {
      char path[1024];
      snprintf(path, sizeof(path), "%s/%s.clif", dir, name);
      FILE *f = fopen(path, "w");
      if (f) {
         mf_clif_dump(job->dev, submit, job->bos, job->bo_count, f, true);
         fclose(f);
      }
   }
   return errors == 0;
}
