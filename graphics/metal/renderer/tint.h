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

_Static_assert(sizeof(enum rv_again) == 4 && RV_AGAIN_DONE == 0 && RV_AGAIN_LATER == 1 && RV_AGAIN_FAILED == 2 &&
               PECTIN_DIRECT_SCANOUT == 21 && MFWS_OPEN == -1, "tint status");

bool pectin_tint_start(void *(*entry)(void *), void *device);
void *pectin_tint_device(void *start);
enum rv_again pectin_end_tint(mach_port_t conn, int drawn, uint32_t surface, uint32_t buffer, uint64_t job,
                              unsigned display, uint32_t *holds);
kern_return_t pectin_follow_tints(mach_port_t waiting, PectinTintDraw draw, void *context);
