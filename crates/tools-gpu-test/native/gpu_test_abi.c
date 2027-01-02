/* Native ABI adapters for crates/tools-gpu-test. The signal
 * probe must handle both the fault and siglongjmp inside this C frame. */
#include "mfv3d.h"
#include "mfv3d_iokit.h"

#include <setjmp.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

_Static_assert(_IOLBF == 1, "diagnostic line buffering");
_Static_assert(PECTIN_GPU_INFO == 0 && sizeof(PectinGpuInfo) == 136 && _Alignof(PectinGpuInfo) == 8,
               "diagnostic kernel information");
#define GPU_INFO(field, offset) _Static_assert(offsetof(PectinGpuInfo, field) == (offset), #field)
GPU_INFO(hub_ident0, 0);
GPU_INFO(core_ident0, 16);
GPU_INFO(core_ident1, 20);
GPU_INFO(ver, 28);
GPU_INFO(iprev, 32);
GPU_INFO(total_qpus, 36);
GPU_INFO(va_width, 40);
GPU_INFO(v3d_cur_hz, 64);
GPU_INFO(temp_millic, 76);
GPU_INFO(self_test_pass, 84);
GPU_INFO(csd_self_test_pass, 92);
GPU_INFO(tfu_jobs, 112);
GPU_INFO(cl_jobs, 120);
#undef GPU_INFO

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

/* Return a negative result on a signal so the owner leaves that mapping alone. */
int
pectin_gpu_probe(struct mf_bo *bo)
{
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
   return sig == 0 ? ok : -1;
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
