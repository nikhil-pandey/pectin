/* Mesa 26.3.2 inline addresses, generated constants, LP64 checks and
 * host SDK adapters. Rust owns NIR traversal, pass order and validation. */
#include "mfv3d_offline.h"
#include "mfv3d_iokit.h"
#include "broadcom/common/v3d_device_info.h"
#include "drm-uapi/v3d_drm.h"

#include <errno.h>
#include <pthread.h>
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

#ifndef PECTIN_DEVICE_LAYOUT_ONLY
#include <dirent.h>
#include <dispatch/dispatch.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <mach-o/loader.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>
#include "broadcom/common/v3d_debug.h"
#include "broadcom/compiler/v3d_compiler.h"
#include "broadcom/qpu/qpu_disasm.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include "util/half_float.h"
#include "util/mesa-blake3.h"
#include "util/ralloc.h"
#include "nir_options.h"
#include "program_layout.h"

#define SIZE(type, bytes) _Static_assert(sizeof(struct type) == (bytes), #type)
#define FIELD(type, field, offset) _Static_assert(offsetof(struct type, field) == (offset), #type "." #field)
SIZE(mf_shader, 32);
FIELD(mf_shader, bo, 8);
FIELD(mf_shader, prog_data, 24);
SIZE(mf_render_pipeline, 256);
FIELD(mf_render_pipeline, spill_bo, 120);
FIELD(mf_render_pipeline, gs_bin, 168);
SIZE(mf_compute_pipeline, 64);
FIELD(mf_compute_pipeline, spill_bo, 48);
SIZE(mf_fs_inputs, 72);
SIZE(mf_fs_ms, 55);
SIZE(vpm_config, 28);
SIZE(v3d_key, 12);
SIZE(v3d_vs_key, 88);
FIELD(v3d_vs_key, is_coord, 84);
SIZE(v3d_gs_key, 80);
FIELD(v3d_gs_key, is_coord, 77);
SIZE(v3d_fs_key, 296);
FIELD(v3d_fs_key, color_fmt, 28);
FIELD(v3d_fs_key, logicop_func, 284);
SIZE(v3d_varying_slot, 1);
SIZE(mesa_blake3, 1912);
_Static_assert(V3D_MAX_ANY_STAGE_INPUTS == 64 && V3D_MAX_FS_INPUTS == 64 && V3D_MAX_GS_INPUTS == 64,
               "varying slot bounds");
_Static_assert(V3D_MAX_DRAW_BUFFERS == 8 && V3D_MAX_SAMPLES == 4 &&
               FRAG_RESULT_DATA0 == 4 && FRAG_RESULT_SAMPLE_MASK == 3,
               "fragment output masks");
_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8 &&
               sizeof(nir_cursor) == 16 && _Alignof(nir_cursor) == 8 && offsetof(nir_builder, cursor) == 0 &&
               offsetof(nir_builder, shader) == 24 && offsetof(nir_builder, impl) == 32, "NIR builder");
_Static_assert(sizeof(nir_variable_mode) == 4 && nir_var_shader_in == (1 << 2) &&
               nir_var_shader_out == (1 << 3), "shader variables");
_Static_assert(sizeof(mesa_shader_stage) == 4 && MESA_SHADER_VERTEX == 0 && MESA_SHADER_GEOMETRY == 3 &&
               MESA_SHADER_FRAGMENT == 4 && MESA_SHADER_COMPUTE == 5, "stage ids");
_Static_assert(VARYING_SLOT_PSIZ == 12 && VARYING_SLOT_LAYER == 22 &&
               VARYING_SLOT_VAR0 == 32 && VARYING_SLOT_VAR31 == 63, "vertex outputs");

/* u_format_gen.h is generated during the Mesa build. Fail the native build
 * if a generated enum changes under the host key parity test. */
#define CHECK_FORMAT(name, id) _Static_assert(PIPE_FORMAT_##name == (id), #name)
CHECK_FORMAT(R16G16B16A16_FLOAT, 56);
CHECK_FORMAT(R16G16_FLOAT, 54);
CHECK_FORMAT(R16_FLOAT, 53);
CHECK_FORMAT(R32G32B32A32_FLOAT, 24);
CHECK_FORMAT(R32G32_FLOAT, 22);
CHECK_FORMAT(R32_FLOAT, 21);
CHECK_FORMAT(R8_UNORM, 81);
CHECK_FORMAT(R8G8_UNORM, 82);
CHECK_FORMAT(B5G6R5_UNORM, 309);
CHECK_FORMAT(A4B4G4R4_UNORM, 307);
CHECK_FORMAT(A1B5G5R5_UNORM, 301);
CHECK_FORMAT(R10G10B10A2_UNORM, 114);
CHECK_FORMAT(R11G11B10_FLOAT, 124);
CHECK_FORMAT(R8G8B8A8_SRGB, 346);
CHECK_FORMAT(R16G16_UINT, 46);
CHECK_FORMAT(R8_SINT, 77);
CHECK_FORMAT(R8G8_UINT, 74);
CHECK_FORMAT(R8G8_SINT, 78);
CHECK_FORMAT(R8G8B8A8_UINT, 76);
CHECK_FORMAT(R8G8B8A8_SINT, 80);
CHECK_FORMAT(R16_UINT, 45);
CHECK_FORMAT(R16_SINT, 49);
CHECK_FORMAT(R16G16_SINT, 50);
CHECK_FORMAT(R16G16B16A16_UINT, 48);
CHECK_FORMAT(R16G16B16A16_SINT, 52);
CHECK_FORMAT(R32_SINT, 17);
CHECK_FORMAT(R32G32_UINT, 14);
CHECK_FORMAT(R32G32_SINT, 18);
CHECK_FORMAT(R32G32B32A32_UINT, 16);
CHECK_FORMAT(R32G32B32A32_SINT, 20);
CHECK_FORMAT(R10G10B10A2_UINT, 112);
CHECK_FORMAT(R16_UNORM, 57);
CHECK_FORMAT(R16G16_UNORM, 58);
CHECK_FORMAT(R16G16B16A16_UNORM, 60);
CHECK_FORMAT(R16_SNORM, 61);
CHECK_FORMAT(R16G16_SNORM, 62);
CHECK_FORMAT(R16G16B16A16_SNORM, 64);
CHECK_FORMAT(R8_SNORM, 85);
CHECK_FORMAT(R8G8_SNORM, 86);
CHECK_FORMAT(R8G8B8A8_SNORM, 88);
CHECK_FORMAT(R9G9B9E5_FLOAT, 367);
CHECK_FORMAT(R32_UINT, 13);
CHECK_FORMAT(R8_UINT, 73);
CHECK_FORMAT(R8G8B8A8_UNORM, 84);
#undef CHECK_FORMAT

/* AIR, V3D and template restoration share this single immutable record. */
const nir_shader_compiler_options *const pectin_v3d_nir_options = &pectin_v3d71_options;

_Static_assert(sizeof(struct blob) == 32 && _Alignof(struct blob) == 8 &&
               offsetof(struct blob, data) == 0 && offsetof(struct blob, allocated) == 8 &&
               offsetof(struct blob, size) == 16 && offsetof(struct blob, fixed_allocation) == 24 &&
               offsetof(struct blob, out_of_memory) == 25, "NIR storage");
_Static_assert(sizeof(struct blob_reader) == 32 && _Alignof(struct blob_reader) == 8, "NIR reader");
/* Pinned LP64 shader_info prefix shared by V3D and the Metal compiler.
 * Clang packs stage in the signed byte after spec and the shared-layout
 * flags in the byte immediately preceding use_legacy_math_rules. */
_Static_assert(offsetof(nir_shader, options) == 40 && sizeof(((nir_shader *)0)->options) == 8 &&
               offsetof(nir_shader, info.internal) == 64 && sizeof(((nir_shader *)0)->info.internal) == 1 &&
               offsetof(nir_shader, info.spec) == 104 && sizeof(((nir_shader *)0)->info.spec) == 8 &&
               MESA_SHADER_NONE == -1 && offsetof(nir_shader, info.prev_stage_has_xfb) == 115 &&
               offsetof(nir_shader, info.use_legacy_math_rules) == 407, "NIR shader flags");
_Static_assert(sizeof(nir_shader) >= 424 && _Alignof(nir_shader) == 8 && offsetof(nir_shader, info.fs) == 416 &&
               offsetof(nir_shader, info.num_textures) == 116 && sizeof(((nir_shader *)0)->info.num_textures) == 1 &&
               offsetof(nir_shader, info.num_images) == 120 && sizeof(((nir_shader *)0)->info.num_images) == 1 &&
               offsetof(nir_shader, info.inlinable_uniform_dw_offsets) == 392 &&
               sizeof(((nir_shader *)0)->info.inlinable_uniform_dw_offsets) == 8 &&
               offsetof(nir_shader, info.outputs_written) == 144 && sizeof(((nir_shader *)0)->info.outputs_written) == 8 &&
               offsetof(nir_shader, info.bit_sizes_float) == 402 && offsetof(nir_shader, info.bit_sizes_int) == 403 &&
               offsetof(nir_shader, info.shared_size) == 364 && sizeof(((nir_shader *)0)->info.shared_size) == 4 &&
               offsetof(nir_shader, info.workgroup_size) == 376 && sizeof(((nir_shader *)0)->info.workgroup_size) == 6,
               "compute and render metadata");
_Static_assert(offsetof(nir_shader, info.gs.output_primitive) == 416 &&
               offsetof(nir_shader, info.gs.input_primitive) == 417 && sizeof(enum mesa_prim) == 1 &&
               offsetof(nir_shader, info.gs.vertices_out) == 418 && sizeof(((nir_shader *)0)->info.gs.vertices_out) == 2 &&
               offsetof(nir_shader, info.gs.invocations) == 420 && sizeof(((nir_shader *)0)->info.gs.invocations) == 1 &&
               sizeof(((nir_shader *)0)->info.gs) == 6, "NIR geometry primitive and stream fields");

/* Keep the existing V3D process-wide debug setting on Mesa's side of
 * the boundary. The shader's internal flag belongs to its private root. */
uint32_t
pectin_nir_debug(bool dump)
{
   if (dump)
      v3d_process_debug_variable();
   return v3d_mesa_debug;
}

/* Only dyld supplies this image. Its load commands remain mapped for
 * the lifetime of the caller. The Linux fixture supplies the same prefix. */
_Static_assert(LC_UUID == 0x1b && sizeof(struct load_command) == 8 &&
               offsetof(struct load_command, cmdsize) == 4 && sizeof(struct uuid_command) == 24 &&
               offsetof(struct uuid_command, uuid) == 8, "Mach-O UUID command");

const uint8_t *
pectin_shader_commands(uint32_t *count)
{
   Dl_info info;
   if (!dladdr((const void *)&pectin_shader_commands, &info) || !info.dli_fbase)
      return NULL;
   const struct mach_header_64 *mh = info.dli_fbase;
   if (mh->magic != MH_MAGIC_64)
      return NULL;
   *count = mh->ncmds;
   return (const void *)(mh + 1);
}

/* File flags, mode_t and errno come from the host headers. */
const struct pectin_shader_file_options {
   int cache, read_flags, create_flags, directory_access;
} pectin_shader_file_options = {
   _CS_DARWIN_USER_CACHE_DIR, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK,
   O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, W_OK | X_OK,
};
SIZE(pectin_shader_file_options, 16);
_Static_assert(S_IFMT == 0170000 && S_IFDIR == 0040000 && S_IFREG == 0100000 &&
               sizeof(uid_t) == 4 && sizeof(pid_t) == 4, "cache metadata");

bool
pectin_shader_mkdir(const char *path)
{
   return !mkdir(path, 0700) || errno == EEXIST;
}

/* Keep all stat and DIR accesses on the SDK-selected inode ABI, including
 * the x86-64 slice. A null path selects the already opened descriptor. */
struct pectin_shader_status {
   uint64_t size;
   uint32_t owner, mode;
};
SIZE(pectin_shader_status, 16);
FIELD(pectin_shader_status, owner, 8);
FIELD(pectin_shader_status, mode, 12);

bool
pectin_shader_stat(const char *path, int fd, struct pectin_shader_status *out)
{
   struct stat st;
   if (path ? lstat(path, &st) : fstat(fd, &st))
      return false;
   *out = (struct pectin_shader_status){ st.st_size, st.st_uid, st.st_mode };
   return true;
}

DIR *pectin_shader_opendir(const char *path) { return opendir(path); }
void pectin_shader_closedir(DIR *dir) { closedir(dir); }

struct pectin_shader_metadata {
   uint64_t size;
   int64_t seconds, nanos;
};
SIZE(pectin_shader_metadata, 24);
#undef SIZE
#undef FIELD

const char *
pectin_shader_next(DIR *dir, struct pectin_shader_metadata *out, uint32_t *mode)
{
   struct dirent *entry = readdir(dir);
   if (!entry)
      return NULL;
   struct stat st;
   if (fstatat(dirfd(dir), entry->d_name, &st, AT_SYMLINK_NOFOLLOW)) {
      *mode = 0;
   } else {
      *mode = st.st_mode;
      *out = (struct pectin_shader_metadata){ st.st_size, st.st_mtimespec.tv_sec, st.st_mtimespec.tv_nsec };
   }
   return entry->d_name;
}

bool
pectin_shader_unlink(DIR *dir, const char *name)
{
   return !unlinkat(dirfd(dir), name, 0) || errno == ENOENT;
}

/* Keep pthread storage and dispatch queue attributes in their defining SDK. */
struct pectin_shader_sync {
   pthread_mutex_t lock;
   pthread_cond_t done;
   dispatch_queue_t writer;
};

/* The allocation stays stationary. Rust borrows the three opaque objects
 * until the last compiler returns and the writer queue has drained. */
struct pectin_shader_handles {
   pthread_mutex_t *lock;
   pthread_cond_t *done;
   dispatch_queue_t writer;
};
_Static_assert(sizeof(struct pectin_shader_handles) == 24 && _Alignof(struct pectin_shader_handles) == 8,
               "shader handles");
_Static_assert(offsetof(struct pectin_shader_handles, lock) == 0 &&
               offsetof(struct pectin_shader_handles, done) == 8 &&
               offsetof(struct pectin_shader_handles, writer) == 16, "shader handle fields");

struct pectin_shader_sync *
pectin_shader_sync_create(struct pectin_shader_handles *out)
{
   struct pectin_shader_sync *sync = calloc(1, sizeof(*sync));
   if (!sync)
      return NULL;
   if (pthread_mutex_init(&sync->lock, NULL)) {
      free(sync);
      return NULL;
   }
   if (pthread_cond_init(&sync->done, NULL)) {
      pthread_mutex_destroy(&sync->lock);
      free(sync);
      return NULL;
   }
   sync->writer = dispatch_queue_create("pectin.shader-cache", dispatch_queue_attr_make_with_qos_class(
                                             DISPATCH_QUEUE_SERIAL, QOS_CLASS_UTILITY, 0));
   *out = (struct pectin_shader_handles){&sync->lock, &sync->done, sync->writer};
   return sync;
}

#ifndef __APPLE__
/* The non-Darwin comparison headers can supply dispatch as macros. */
void
pectin_shader_async(dispatch_queue_t queue, void *arg, void (*work)(void *))
{
   dispatch_async_f(queue, arg, work);
}

void
pectin_shader_drain(dispatch_queue_t queue, void *arg, void (*work)(void *))
{
   dispatch_sync_f(queue, arg, work);
}
#endif

void
pectin_shader_sync_free(struct pectin_shader_sync *s)
{
   if (s->writer)
      dispatch_release(s->writer);
   pthread_cond_destroy(&s->done);
   pthread_mutex_destroy(&s->lock);
   free(s);
}

/* QSTATS follows the selected native build, independently of which
 * Rust workload or Metal slice requests the shader log. */
#if PECTIN_GRAPHICS_DIAGNOSTICS
const bool pectin_shader_statistics = true;
#else
const bool pectin_shader_statistics = false;
#endif

/* src/qpu.rs reads only the tag and the selected arm of Mesa's unpacked record. */
_Static_assert(sizeof(struct v3d_qpu_instr) == 92 && _Alignof(struct v3d_qpu_instr) == 4 &&
               offsetof(struct v3d_qpu_instr, type) == 0 && sizeof(enum v3d_qpu_instr_type) == 4 &&
               V3D_QPU_INSTR_TYPE_ALU == 0 && V3D_QPU_INSTR_TYPE_BRANCH == 1 &&
               offsetof(struct v3d_qpu_instr, sig) == 4 && sizeof(struct v3d_qpu_sig) == 3 &&
               offsetof(struct v3d_qpu_instr, sig_addr) == 7, "unpacked QPU instruction");
_Static_assert(sizeof(struct v3d_qpu_alu_instr) == 56 && sizeof(struct v3d_qpu_branch_instr) == 24 &&
               offsetof(struct v3d_qpu_instr, alu.add.op) == 36 && sizeof(enum v3d_qpu_add_op) == 4 &&
               offsetof(struct v3d_qpu_instr, alu.add.waddr) == 56 &&
               offsetof(struct v3d_qpu_instr, alu.add.magic_write) == 57 &&
               offsetof(struct v3d_qpu_instr, alu.mul.op) == 64 && sizeof(enum v3d_qpu_mul_op) == 4 &&
               offsetof(struct v3d_qpu_instr, alu.mul.waddr) == 84 &&
               offsetof(struct v3d_qpu_instr, alu.mul.magic_write) == 85 &&
               offsetof(struct v3d_qpu_instr, branch.ub) == 52, "QPU opcodes and write addresses");
_Static_assert(V3D_QPU_A_BALLOT == 96 && V3D_QPU_A_SETNNMODE_UU == 103 &&
               V3D_QPU_A_SETNNMODE_SU == 104 && V3D_QPU_A_SETNNMODE_US == 105 &&
               V3D_QPU_A_SETNNMODE_SS == 106 && V3D_QPU_M_UMUL24_RTOP0 == 3 &&
               V3D_QPU_M_V8DOT == 21, "QPU opcodes");

_Static_assert(sizeof(nir_scalar) == 16 && _Alignof(nir_scalar) == 8 &&
               offsetof(nir_scalar, def) == 0 && offsetof(nir_scalar, comp) == 8, "NIR scalar");
_Static_assert(sizeof(nir_instr) == 32 && _Alignof(nir_instr) == 8 &&
               offsetof(nir_instr, type) == 24 && sizeof(nir_instr_type) == 1 &&
               nir_instr_type_alu == 0 && nir_instr_type_load_const == 5, "NIR instruction tag");
_Static_assert(sizeof(nir_alu_instr) == 64 && _Alignof(nir_alu_instr) == 8 &&
               offsetof(nir_alu_instr, instr) == 0 && offsetof(nir_alu_instr, def) == 32 &&
               offsetof(nir_alu_instr, op) == 56 && sizeof(nir_op) == 4 &&
               offsetof(nir_alu_instr, src) == 64 && NIR_FP_MATH_CONTROL_BIT_COUNT == 6 &&
               nir_fp_exact == 56, "NIR ALU header");
_Static_assert(sizeof(nir_src) == 32 && _Alignof(nir_src) == 8 && offsetof(nir_src, use_link) == 8 &&
               offsetof(nir_src, ssa) == 24 && offsetof(nir_def, uses) == 0 &&
               sizeof(struct list_head) == 16 && _Alignof(struct list_head) == 8 &&
               offsetof(struct list_head, next) == 8, "NIR source use links");
_Static_assert(sizeof(nir_alu_src) == 48 && _Alignof(nir_alu_src) == 8 &&
               offsetof(nir_alu_src, src) == 0 && offsetof(nir_alu_src, src.ssa) == 24 && offsetof(nir_alu_src, swizzle) == 32 &&
               sizeof(((nir_alu_src *)0)->swizzle) == 16, "NIR ALU source");
_Static_assert(sizeof(nir_op_info) == 56 && _Alignof(nir_op_info) == 8 &&
               offsetof(nir_op_info, name) == 0 && offsetof(nir_op_info, num_inputs) == 8 &&
               offsetof(nir_op_info, output_size) == 9 && NIR_ALU_TYPE_SIZE_MASK == 0x79 &&
               offsetof(nir_op_info, output_type) == 10 && offsetof(nir_op_info, input_types) == 27 &&
               offsetof(nir_op_info, valid_fp_math_ctrl) == 49 && sizeof(((nir_op_info *)0)->valid_fp_math_ctrl) == 1 &&
               sizeof(nir_alu_type) == 1 && NIR_ALU_MAX_INPUTS == 16 && nir_num_opcodes == 452 &&
               NIR_ALU_TYPE_BASE_TYPE_MASK == 0x86 && nir_type_float == 128, "NIR opcode metadata");

/* Mesa's inline helpers handle conditional architectures,
 * scalar source resolution and the active constant union member. */
const struct pectin_half_ops {
   __typeof__(&nir_scalar_as_float) scalar_float;
   __typeof__(&nir_scalar_chase_alu_src) source;
   __typeof__(&_mesa_float_to_half) to_half;
   __typeof__(&_mesa_half_to_float) from_half;
} pectin_half_ops = {
   nir_scalar_as_float, nir_scalar_chase_alu_src, _mesa_float_to_half, _mesa_half_to_float,
};
_Static_assert(sizeof(struct pectin_half_ops) == 32 && _Alignof(struct pectin_half_ops) == 8 &&
               offsetof(struct pectin_half_ops, source) == 8 && offsetof(struct pectin_half_ops, to_half) == 16 &&
               offsetof(struct pectin_half_ops, from_half) == 24,
               "NIR half helpers");

_Static_assert(sizeof(nir_intrinsic_instr) == 112 && _Alignof(nir_intrinsic_instr) == 8 &&
               offsetof(nir_intrinsic_instr, instr) == 0 && offsetof(nir_intrinsic_instr, def) == 32 &&
               offsetof(nir_intrinsic_instr, intrinsic) == 56 && offsetof(nir_intrinsic_instr, src) == 112 &&
               sizeof(((nir_intrinsic_instr *)0)->intrinsic) == 4, "NIR intrinsic header");

_Static_assert(sizeof(nir_io_semantics) == 8 && _Alignof(nir_io_semantics) == 4,
               "NIR output semantics");

_Static_assert(sizeof(nir_lower_io_options) == 4 && sizeof(nir_address_format) == 4 &&
               nir_address_format_32bit_offset == 9 && nir_var_mem_shared == (1u << 24),
               "NIR shared and varying IO");
_Static_assert(sizeof(nir_lower_sysvals_to_varyings_options) == 1 &&
               _Alignof(nir_lower_sysvals_to_varyings_options) == 1 &&
               sizeof(nir_lower_compute_system_values_options) == 16 &&
               _Alignof(nir_lower_compute_system_values_options) == 4 &&
               offsetof(nir_lower_compute_system_values_options, num_workgroups) == 4,
               "NIR system value options");
_Static_assert(__builtin_types_compatible_p(__typeof__(&nir_assign_io_var_locations),
                                           void (*)(nir_shader *, nir_variable_mode)),
               "NIR location assignment");

/* Mesa 26.3.2 nir.h and nir_builder.h. Rust walks the lists and
 * preserves NIR_PASS ordering. Bind the inline helpers and the validators
 * selected by the same NDEBUG setting as the other Mesa passes. */
_Static_assert(sizeof(nir_variable_mode) == 4 && nir_var_shader_out == (1u << 3) &&
               nir_var_function_temp == (1u << 23), "NIR cleanup modes");
_Static_assert(sizeof(nir_metadata) == 4 && nir_metadata_none == 0 &&
               nir_metadata_control_flow == 0x83 && (uint32_t)nir_metadata_all == ~8u,
               "Rust NIR pass metadata");
_Static_assert(sizeof(nir_function) == 104 && _Alignof(nir_function) == 8 && offsetof(nir_function, impl) == 48 &&
               nir_instr_type_intrinsic == 4, "NIR traversal");
_Static_assert(sizeof(nir_shader) == 584 && offsetof(nir_shader, nir_pass_depth) == 572 &&
               sizeof(((nir_shader *)0)->nir_pass_depth) == 4 && offsetof(nir_shader, nir_pass_recursed) == 576 &&
               sizeof(((nir_shader *)0)->nir_pass_recursed) == 1, "NIR print state");
_Static_assert(NIR_DEBUG_CLONE == 1 && NIR_DEBUG_SERIALIZE == 2 && NIR_DEBUG_EXTENDED_VALIDATION == 8 &&
               NIR_DEBUG_INVALIDATE_METADATA == (1u << 23), "NIR pass debug flags");

#define PASS_INLINE(name) __typeof__(&name) const pectin_pass_##name = name
PASS_INLINE(nir_foreach_function_with_impl_first);
PASS_INLINE(nir_foreach_function_with_impl_next);
PASS_INLINE(nir_shader_get_entrypoint);
PASS_INLINE(nir_start_block);
PASS_INLINE(nir_block_first_instr);
PASS_INLINE(nir_instr_next);
PASS_INLINE(nir_builder_create);
PASS_INLINE(nir_before_instr);
PASS_INLINE(nir_after_instr);
PASS_INLINE(nir_src_is_if);
PASS_INLINE(nir_src_use_instr);
PASS_INLINE(nir_intrinsic_component);
PASS_INLINE(nir_intrinsic_write_mask);
PASS_INLINE(nir_intrinsic_io_semantics);
PASS_INLINE(should_skip_nir);
PASS_INLINE(should_print_nir);
PASS_INLINE(simple_mtx_lock);
PASS_INLINE(simple_mtx_unlock);
PASS_INLINE(nir_metadata_set_validation_flag);
PASS_INLINE(nir_metadata_check_validation_flag);
PASS_INLINE(nir_metadata_require_most);
PASS_INLINE(nir_validate_shader);
PASS_INLINE(nir_validate_progress_setup);
PASS_INLINE(nir_validate_progress_finish);
#undef PASS_INLINE

#ifndef NDEBUG
const uint32_t *const pectin_pass_debug = &nir_debug;
#else
const uint32_t *const pectin_pass_debug = NULL;
#endif
simple_mtx_t *const pectin_pass_mutex = &nir_print_lock;

/* Both LP64 targets pack mode in data bits 0–25, interpolation in 39–41,
 * location_frac in 42–43 and compact in bit 44. */
_Static_assert(offsetof(nir_shader, variables.head_sentinel.next) == 8 &&
               offsetof(nir_shader, variables.tail_sentinel) == 24 && sizeof(struct exec_node) == 16 &&
               offsetof(nir_variable, node.next) == 0 && offsetof(nir_variable, type) == 16 &&
               offsetof(nir_variable, name) == 24 && offsetof(nir_variable, data) == 32 &&
               offsetof(nir_variable, data.location) == 68 && sizeof(((nir_variable *)0)->data.location) == 4 &&
               offsetof(nir_variable, data.driver_location) == 76 && sizeof(((nir_variable *)0)->data.driver_location) == 4,
               "NIR shader variable list");
_Static_assert(nir_var_shader_in == (1u << 2) && nir_var_shader_out == (1u << 3) &&
               nir_var_shader_temp == (1u << 22), "NIR shader variable modes");
__typeof__(&glsl_type_is_struct) const pectin_nir_is_struct = glsl_type_is_struct;
__typeof__(&glsl_get_vector_elements) const pectin_nir_elements_in_type = glsl_get_vector_elements;

_Static_assert(VARYING_SLOT_MAX == 64 && INTERP_MODE_FLAT == 2, "layer varying");
_Static_assert(MESA_PRIM_POINTS == 0 && MESA_PRIM_LINES == 1 && MESA_PRIM_LINE_STRIP == 3 &&
               MESA_PRIM_TRIANGLES == 4 && MESA_PRIM_TRIANGLE_STRIP == 5, "geometry primitives");
_Static_assert(sizeof(nir_def) == 24 && _Alignof(nir_def) == 8 &&
               offsetof(nir_def, num_components) == 20 && sizeof(((nir_def *)0)->num_components) == 1 &&
               offsetof(nir_def, bit_size) == 21 && sizeof(((nir_def *)0)->bit_size) == 1,
               "NIR definition width and channels");

/* The generated Mesa builders take an index record by value. */
_Static_assert(sizeof(struct _nir_emit_vertex_indices) == 8 && _Alignof(struct _nir_emit_vertex_indices) == 4 &&
               offsetof(struct _nir_emit_vertex_indices, stream_id) == 4 &&
               sizeof(struct _nir_end_primitive_indices) == 8 && _Alignof(struct _nir_end_primitive_indices) == 4 &&
               offsetof(struct _nir_end_primitive_indices, stream_id) == 4, "NIR geometry stream");

const struct pectin_shader_ops {
   __typeof__(&nir_build_deref_var) deref;
   __typeof__(&nir_build_deref_array_imm) element;
   __typeof__(&nir_load_deref) load;
   __typeof__(&nir_imm_int) integer;
   __typeof__(&nir_u2u32) u32;
   __typeof__(&nir_load_primitive_id) primitive_id;
   __typeof__(&nir_iand_imm) and_imm;
   __typeof__(&nir_i2b) to_bool;
   __typeof__(&nir_bcsel) select;
   __typeof__(&nir_copy_deref) copy;
   __typeof__(&nir_store_var) store;
   __typeof__(&_nir_build_emit_vertex) emit;
   __typeof__(&_nir_build_end_primitive) end;
   __typeof__(&nir_imm_floatN_t) float_imm;
   __typeof__(&nir_channel) channel;
   __typeof__(&nir_vec) vector;
   __typeof__(&nir_umin_imm) umin_imm;
   __typeof__(&nir_iadd) add;
   __typeof__(&nir_load_base_workgroup_id) group_base;
   __typeof__(&nir_def_replace) replace;
   __typeof__(&nir_src_rewrite) rewrite;
   __typeof__(&nir_def_rewrite_uses_after) rewrite_after;
   uint32_t store_output, raster_samples, workgroup_id;
} pectin_shader_ops = {
   nir_build_deref_var, nir_build_deref_array_imm, nir_load_deref, nir_imm_int, nir_u2u32,
   nir_load_primitive_id, nir_iand_imm, nir_i2b, nir_bcsel, nir_copy_deref, nir_store_var,
   _nir_build_emit_vertex, _nir_build_end_primitive, nir_imm_floatN_t, nir_channel, nir_vec, nir_umin_imm,
   nir_iadd, nir_load_base_workgroup_id, nir_def_replace, nir_src_rewrite, nir_def_rewrite_uses_after,
   nir_intrinsic_store_output, nir_intrinsic_load_rasterization_samples_amd, nir_intrinsic_load_workgroup_id,
};
_Static_assert(sizeof(struct pectin_shader_ops) == 192 && _Alignof(struct pectin_shader_ops) == 8 &&
               offsetof(struct pectin_shader_ops, primitive_id) == 40 &&
               offsetof(struct pectin_shader_ops, copy) == 72 &&
               offsetof(struct pectin_shader_ops, end) == 96 &&
               offsetof(struct pectin_shader_ops, float_imm) == 104 &&
               offsetof(struct pectin_shader_ops, group_base) == 144 &&
               offsetof(struct pectin_shader_ops, rewrite_after) == 168 &&
               offsetof(struct pectin_shader_ops, store_output) == 176 &&
               offsetof(struct pectin_shader_ops, workgroup_id) == 184, "shader builders");

#endif /* !PECTIN_DEVICE_LAYOUT_ONLY */
