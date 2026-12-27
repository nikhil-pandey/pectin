#include "../../drivers/video/hevcfe.h"
#include <assert.h>
#include <string.h>

enum hfe_status driver_sizes(uint32_t, uint32_t, uint32_t, struct hfe_sizes *);

// The original layout workload calls this wrapper. Both implementations must
// leave output untouched on failure and initialize all 11 words on success.
enum hfe_status checked_sizes(uint32_t width, uint32_t height, uint32_t depth, struct hfe_sizes *out) {
    struct hfe_sizes reference;
    memset(&reference, 0xa5, sizeof reference);
    if (out) memset(out, 0xa5, sizeof *out);
    enum hfe_status status = driver_sizes(width, height, depth, out ? &reference : NULL);
    assert(hfe_sizes(width, height, depth, out) == status);
    assert(!out || !memcmp(&reference, out, sizeof reference));
    return status;
}
