#pragma once
#include "context.h"
#include "../../compositor/mfws.h"

// PECTIN_DIRECT_SCANOUT 8 sleeps in the kernel until the picture on a display needs other colors.
//
// macOS holds a lock of the connection during every call into the driver. Calls share it, but mapping memory takes it
// alone. This sleep can last for days, so on the connection that draws, the next buffer that WindowServer maps would
// wait as long and the screen would freeze. The sleep therefore has a connection of its own, and the kernel refuses it
// on the other one.
enum rv_again { RV_AGAIN_DONE, RV_AGAIN_LATER, RV_AGAIN_FAILED };
typedef enum rv_again (*PectinTintDraw)(void *context, unsigned display, uint32_t surface);

#if defined(PECTIN_METAL_RENDER_REFERENCE) || defined(PECTIN_TINT_REFERENCE)
// Hands the back buffer over after an attempt to draw in it. `drawn`: from mfws_draw_alone. `holds`: the surface whose
// conversion the compositor can continue in that buffer. While macOS draws, nothing was sent to the GPU and both stay
// as they were. Otherwise macOS converts its next picture whole.
static inline enum rv_again pectin_end_tint(mach_port_t conn, int drawn, uint32_t surface, uint32_t buffer, uint64_t job,
                                            unsigned display, uint32_t *holds) {
    const bool untouched = drawn == MFWS_OPEN;
    if (!untouched) *holds = 0;
    const uint64_t in[5] = {drawn == 1 ? 1 : 2, surface, buffer, drawn == 1 ? job : untouched, display};
    const kern_return_t kr = IOConnectCallScalarMethod(conn, PECTIN_DIRECT_SCANOUT, in, 5u, NULL, NULL);
    if (untouched) return RV_AGAIN_LATER;
    if (drawn != 1) return RV_AGAIN_FAILED;
    return kr == KERN_SUCCESS ? RV_AGAIN_DONE : RV_AGAIN_LATER;
}

// Returns when the driver ends the wait for good.
static inline kern_return_t pectin_follow_tints(mach_port_t waiting, PectinTintDraw draw, void *context) {
    uint64_t in[4] = {8, 0, UINT32_MAX, UINT32_MAX};   // no change has that number
    for (;;) {
        uint64_t out[3] = {0};
        uint32_t n = 3;
        const kern_return_t kr = IOConnectCallScalarMethod(waiting, PECTIN_DIRECT_SCANOUT, in, 4u, out, &n);
        if (kr == (kern_return_t)0xe00002eb) continue;   // kIOReturnAborted
        if (kr != KERN_SUCCESS || out[0] > 1u) return kr;
        const enum rv_again result = draw(context, (unsigned)out[0], (uint32_t)out[1]);
        if (result == RV_AGAIN_LATER) usleep(2000);
        if (result == RV_AGAIN_FAILED) in[2 + out[0]] = out[2];
    }
}
#else
// The native pthread entry owns the autorelease pool around each draw.
// Rust keeps the two displays’ failed color changes across waits.
struct pectin_tint_wait {
    uint64_t failed[2], change;
    uint32_t display, surface;
    kern_return_t status;
};
_Static_assert(sizeof(struct pectin_tint_wait) == 40 && _Alignof(struct pectin_tint_wait) == 8 &&
               offsetof(struct pectin_tint_wait, failed) == 0 && offsetof(struct pectin_tint_wait, change) == 16 &&
               offsetof(struct pectin_tint_wait, display) == 24 && offsetof(struct pectin_tint_wait, surface) == 28 &&
               offsetof(struct pectin_tint_wait, status) == 32, "tint wait");
_Static_assert(sizeof(enum rv_again) == 4 && RV_AGAIN_DONE == 0 && RV_AGAIN_LATER == 1 && RV_AGAIN_FAILED == 2 &&
               PECTIN_DIRECT_SCANOUT == 21 && MFWS_OPEN == -1, "tint status");

bool pectin_tint_start(void *(*entry)(void *), void *device);
void *pectin_tint_device(void *start);
enum rv_again pectin_end_tint(mach_port_t conn, int drawn, uint32_t surface, uint32_t buffer, uint64_t job,
                              unsigned display, uint32_t *holds);
void pectin_tint_begin(struct pectin_tint_wait *wait);
bool pectin_tint_next(mach_port_t waiting, struct pectin_tint_wait *wait, enum rv_again previous);

static inline kern_return_t pectin_follow_tints(mach_port_t waiting, PectinTintDraw draw, void *context) {
    struct pectin_tint_wait wait;
    pectin_tint_begin(&wait);
    enum rv_again previous = RV_AGAIN_DONE;
    while (pectin_tint_next(waiting, &wait, previous))
        previous = draw(context, wait.display, wait.surface);
    return wait.status;
}
#endif
