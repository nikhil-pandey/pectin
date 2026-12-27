// Include the unchanged native implementation with private entry points.
// On Linux adapt only the three Darwin extensions used by the worker.
#ifndef __APPLE__
#include <pthread.h>
#include <stdint.h>
#include <time.h>

static uint64_t clock_gettime_nsec_np(clockid_t id) {
    struct timespec t;
    clock_gettime(id, &t);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
#define CLOCK_UPTIME_RAW CLOCK_MONOTONIC
#define pthread_setname_np(name) ((void)0)
#define pthread_attr_set_qos_class_np(a, qos, priority) ((void)0)
#endif

#define hfe_init reference_init
#define hfe_nal reference_nal
#define hfe_starts_picture reference_starts_picture
#define hfe_finish reference_finish
#define hfe_next_output reference_next_output
#define hfe_release reference_release
#define hfe_resync reference_resync
#define hfe_active_sps reference_active_sps

#define mhe_probe native_mhe_probe
#define mhe_create native_mhe_create
#define mhe_create_software native_mhe_create_software
#define mhe_parameters native_mhe_parameters
#define mhe_decode native_mhe_decode
#define mhe_finish native_mhe_finish
#define mhe_destroy native_mhe_destroy
#define mhe_available native_mhe_available
#define mhe_in_software native_mhe_in_software
#include "media/hevc/src/engine.c"
