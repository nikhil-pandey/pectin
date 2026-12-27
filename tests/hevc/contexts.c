// Exercise the private context writer without a decoder or a stream.
#include <stdio.h>
#include "../../media/hevc/lib/emit.c"

#ifdef PECTIN_COMPARE_CONTEXTS
uint32_t pectin_test_contexts(uint64_t commands[40], const struct hfe_slice *h);
#endif

int main(void) {
    for (unsigned type = SLICE_B; type <= SLICE_I; ++type) {
        for (unsigned swap = 0; swap < 2; ++swap) {
            for (int qp = -128; qp <= 127; ++qp) {
                uint64_t commands[40];
                struct hfe_fifo fifo = {commands, 40, 0};
                struct hfe_slice h = {.type = type, .cabac_init = swap, .qp = qp};
                contexts(&fifo, &h);
#ifdef PECTIN_COMPARE_CONTEXTS
                uint64_t actual[40];
                if (fifo.count != 40 || pectin_test_contexts(actual, &h) != fifo.count ||
                    memcmp(actual, commands, sizeof actual)) {
                    fprintf(stderr, "CABAC mismatch for type %u, swap %u, qp %d\n", type, swap, qp);
                    return 1;
                }
#endif
                if (fifo.count != 40 || fwrite(commands, sizeof commands, 1, stdout) != 1)
                    return 1;
            }
        }
    }
    return 0;
}
