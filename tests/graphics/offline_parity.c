/* Check the offline callbacks against the results of the original C workload.
 * Link this same fixture with mfv3d_offline.c to recheck an upstream change. */
#include "mfv3d_offline.h"
#include "drm-uapi/v3d_drm.h"

#include <assert.h>
#include <stddef.h>
#include <string.h>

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

static struct mf_offline expected, port;
static struct mf_bo port_bo[MF_OFFLINE_MAX_BOS + 1];

static void
parameters(void)
{
   /* All supported values are nonzero for both simulated revisions. */
   const uint64_t values[DRM_V3D_PARAM_CONTEXT_RESET_COUNTER + 2] = {
      [DRM_V3D_PARAM_V3D_CORE0_IDENT0] = expected.core_ident0,
      [DRM_V3D_PARAM_V3D_CORE0_IDENT1] = expected.core_ident1,
      [DRM_V3D_PARAM_V3D_HUB_IDENT3] = expected.hub_ident3,
      [DRM_V3D_PARAM_SUPPORTS_TFU] = 1,
      [DRM_V3D_PARAM_SUPPORTS_CSD] = 1,
      [DRM_V3D_PARAM_SUPPORTS_CACHE_FLUSH] = 1,
   };
   for (uint32_t id = 0; id <= DRM_V3D_PARAM_CONTEXT_RESET_COUNTER + 1; ++id) {
      uint64_t value = UINT64_MAX;
      bool supported = values[id] != 0;
      assert(mf_offline_ops.get_param(&port, id, &value) == supported);
      assert(value == (supported ? values[id] : UINT64_MAX));
   }
}

static void
allocate(unsigned index, uint32_t size, bool mapped, uint32_t handle, uint32_t offset)
{
   static const unsigned char zero[8192];
   const struct mf_bo initial = {.no_post_sync = true, .upload_bytes = 123, .name = "untouched"};
   struct mf_bo *bo = &port_bo[index];
   *bo = initial;
   /* Only the extra slot is requested while the table is full. */
   bool accepted = index != MF_OFFLINE_MAX_BOS;
   if (index == 0)
      assert(mf_offline_ops.bo_alloc(&port, size, NULL, bo) == accepted);
   else
      assert(mf_offline_ops.bo_alloc_ex(&port, size, "buffer", mapped, bo) == accepted);
   if (accepted) {
      expected.bos[expected.bo_count++] = bo;
      expected.last_handle = handle;
      expected.next_va = offset + size + 4096;
   }
   assert(port.bo_count == expected.bo_count && port.last_handle == expected.last_handle);
   assert(port.next_va == expected.next_va);
   assert(bo->handle == handle && bo->offset == offset && bo->size == (accepted ? size : 0));
   assert(bo->no_sync == (accepted && !mapped) && bo->no_post_sync == initial.no_post_sync);
   assert(bo->upload_bytes == initial.upload_bytes && !memcmp(bo->name, initial.name, sizeof(bo->name)));
   if (accepted && mapped) {
      assert(bo->map && !((uintptr_t)bo->map % 4096));
      assert(size <= sizeof(zero) && !memcmp(zero, bo->map, size));
      memset(bo->map, 0x8c, size);
   } else {
      assert(!bo->map);
   }
}

static void
release(unsigned index)
{
   mf_offline_ops.bo_free(&port, &port_bo[index]);
   assert(!port_bo[index].map);
   --expected.bo_count;
   assert(port.bo_count == expected.bo_count);
   /* Only the last live pointer may move into the vacated slot. */
   for (unsigned i = 0; i < expected.bo_count; ++i) {
      if (expected.bos[i] == &port_bo[index])
         expected.bos[i] = expected.bos[expected.bo_count];
      assert(port.bos[i] == expected.bos[i]);
   }
}

static void
buffers(void)
{
   allocate(0, 8192, true, 1, 0x00100000);
   allocate(1, 4096, false, 2, 0x00103000);
   allocate(2, 4096, true, 3, 0x00105000);
   release(1);
   release(0);
   release(2);

   /* The offline address and handle counters use unsigned 32-bit arithmetic. */
   port.next_va = 0xffffe000u;
   port.last_handle = UINT32_MAX - 1;
   for (unsigned i = 0; i < MF_OFFLINE_MAX_BOS; ++i)
      allocate(i, 4096, i == 0, i - 1, 0xffffe000u + i * 8192);
   assert(port.bo_count == MF_OFFLINE_MAX_BOS);
   allocate(MF_OFFLINE_MAX_BOS, 4096, true, 0, 0);
   release(4);
   allocate(4, 4096, true, MF_OFFLINE_MAX_BOS - 1, 0xffffe000u + MF_OFFLINE_MAX_BOS * 8192);
   for (unsigned i = 0; i < MF_OFFLINE_MAX_BOS; ++i)
      release(i);
   assert(!port.bo_count);
}

static void
submissions(void)
{
   for (unsigned i = 0; i <= MF_OFFLINE_MAX_SUBMITS; ++i) {
      struct mf_submit_cl cl;
      struct mf_submit_tfu tfu;
      struct mf_submit_csd csd;
      /* Clear padding as well as unused slots for bytewise log comparison. */
      memset(&cl, 0, sizeof(cl));
      memset(&tfu, 0, sizeof(tfu));
      memset(&csd, 0, sizeof(csd));
      cl.bcl_start = i + 123;
      cl.bo_nosync_mask = UINT64_MAX - i;
      cl.bo_upload_bytes[MF_MAX_JOB_BOS - 1] = i;
      cl.prefer_userspace_sync = i & 1;
      tfu.icfg = i + 456;
      tfu.bo_post_nosync_mask = i & 15;
      csd.cfg[0] = i + 789;
      csd.bo_post_nosync_mask = UINT64_MAX - i;
      bool accepted = i < MF_OFFLINE_MAX_SUBMITS;
      if (accepted) {
         memcpy(&expected.cl[i], &cl, sizeof(cl));
         memcpy(&expected.tfu[i], &tfu, sizeof(tfu));
         memcpy(&expected.csd[i], &csd, sizeof(csd));
      }
      assert(mf_offline_ops.submit_cl(&port, &cl) == accepted);
      assert(mf_offline_ops.submit_tfu(&port, &tfu) == accepted);
      assert(mf_offline_ops.submit_csd(&port, &csd) == accepted);
   }
   assert(port.cl_count == MF_OFFLINE_MAX_SUBMITS);
   assert(port.tfu_count == MF_OFFLINE_MAX_SUBMITS);
   assert(port.csd_count == MF_OFFLINE_MAX_SUBMITS);
   assert(!memcmp(expected.cl, port.cl, sizeof(port.cl)));
   assert(!memcmp(expected.tfu, port.tfu, sizeof(port.tfu)));
   assert(!memcmp(expected.csd, port.csd, sizeof(port.csd)));
}

int
main(void)
{
   expected.next_va = 0x00100000;
   expected.core_ident0 = 0x07443356;
   expected.core_ident1 = 0x20000441;
   expected.hub_ident3 = 0x00000700;
   memset(&port, 0x5a, sizeof(port));
   mf_offline_init(&port);
   assert(!memcmp(&expected, &port, sizeof(port)));
   assert(!mf_offline_ops.bo_sync);
   assert(mf_offline_ops.wait_idle(&port));
   parameters();
   expected.hub_ident3 = port.hub_ident3 = 10 << 8;
   parameters();
   buffers();
   submissions();
   puts("Offline V3D identity, BO lifetime and all three submission logs match");
   return 0;
}
