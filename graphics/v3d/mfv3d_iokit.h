/* mfv3d_iokit.h - libmfv3d backend over the Pectin kernel's IOAccelV3DUserClient
 * (drivers/gpu/v3d_service.cpp), using only the existing selectors:
 *   0 GET_INFO, 2 CREATE_BO, 3 FREE_BO, 4 SUBMIT_TFU, 5 SUBMIT_CL, 7 CACHE_SYNC
 * and clientMemoryForType(type = BO handle) for CPU mappings.
 *
 * Queued CL and compute submissions use completion sequence numbers.
 * CPU access and release are ordered after the last resource use. */
#ifndef MFV3D_IOKIT_H
#define MFV3D_IOKIT_H

#include "mfv3d.h"
#include "../../drivers/gpu/jobs.h"

#ifdef __cplusplus
extern "C" {
#endif

struct mf_iokit {
   uint32_t service;      /* io_service_t */
   uint32_t conn;         /* io_connect_t */
   PectinGpuInfo info;
   uint64_t last_job_us;  /* kernel-measured duration of the last submit */
   uint32_t last_kr;      /* kern_return_t of the last failing call */
   uint32_t last_fault;   /* PectinJobFault of the last job that failed on the GPU */
   uint32_t live_bos;
   /* uAPI v2: async submit + seqnos, found by
    * probing QUERY_QUEUE at open. Set MFV3D_UAPI=1 in the environment to force v1. */
   bool has_v2;
   bool queued_compute;       /* extended queue statistics and CSD2 */
   unsigned render_pending;   /* retained AIR passes on this connection */
   bool borrowed;              /* conn belongs to someone else (mf_iokit_attach) */
   uint32_t wait_timeout_us;   /* WAIT_SEQNO timeout for synchronous submits (default 2 s) */
};

extern const struct mf_backend_ops mf_iokit_ops;

/* Use a user client someone else opened (e.g. the Metal stand-in's), so BO
 * handles are shared with it; close does not close the connection. */
bool mf_iokit_attach(struct mf_iokit *k, uint32_t conn, FILE *log);

/* Find PectinV3DAccelerator, open a user client and read GET_INFO. */
bool mf_iokit_open(struct mf_iokit *k, FILE *log);
/* Close the user client; the kernel frees any BO this client still owns. */
void mf_iokit_close(struct mf_iokit *k);

#ifdef __cplusplus
}
#endif

#endif
