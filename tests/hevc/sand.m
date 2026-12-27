// Run the guarded workload before timing conversion into real CoreVideo buffers.
#import <AVFoundation/AVFoundation.h>
#include <mach/mach_time.h>
#include "sand_check.h"

static int by(const void *a, const void *b) { double d = *(const double *)a - *(const double *)b; return d < 0 ? -1 : d > 0; }
static void timing(void) {
    mach_timebase_info_data_t tb; mach_timebase_info(&tb);
    for (unsigned big = 0; big < 2; big++) for (unsigned depth = 8; depth <= 10; depth += 2) {
        struct sand_picture p = {.depth = depth, .width = big ? 3840 : 1920, .height = big ? 2160 : 1080};
        unsigned rows = (p.height + 63) / 64 * 64, per = depth == 8 ? 128 : 96, cols = (p.width + per - 1) / per;
        p.chroma = rows * 128; p.pitch = rows * 192; p.bytes = (size_t)cols * p.pitch;
        enum { SETS = 8, ROUNDS = 240 };
        uint8_t *in[SETS]; CVPixelBufferRef out[SETS];  // more than the caches hold, as in playback
        for (int i = 0; i < SETS; i++) { in[i] = malloc(p.bytes); arc4random_buf(in[i], p.bytes);
            CHECK(!CVPixelBufferCreate(0, p.width, p.height, depth == 8 ? '420v' : 'x420', (__bridge CFDictionaryRef)@{(id)kCVPixelBufferIOSurfacePropertiesKey: @{}}, &out[i])); }
        for (unsigned band = p.height; band; band = band == p.height ? 64 : 0) {
            static double ms[ROUNDS];
            for (int r = -SETS; r < ROUNDS; r++) {
                int i = (r + SETS) % SETS; p.base = in[i];
                CVPixelBufferLockBaseAddress(out[i], 0);
                struct sand_planes o = {{CVPixelBufferGetBaseAddressOfPlane(out[i], 0), CVPixelBufferGetBaseAddressOfPlane(out[i], 1)}, {CVPixelBufferGetBytesPerRowOfPlane(out[i], 0), CVPixelBufferGetBytesPerRowOfPlane(out[i], 1)}};
                uint64_t a = mach_absolute_time();
                for (unsigned y = 0; y < p.height; y += band) CHECK(sand_convert(&p, &o, y, MIN(p.height, y + band)));
                if (r >= 0) ms[r] = (double)(mach_absolute_time() - a) * tb.numer / tb.denom / 1e6;
                CVPixelBufferUnlockBaseAddress(out[i], 0);
            }
            qsort(ms, ROUNDS, sizeof *ms, by);
            printf("  %ux%u %2u bit, bands of %4u rows: median %.3f ms, 95%% below %.3f ms (one thread, %d pictures, %d rounds)\n", p.width, p.height, depth, band, ms[ROUNDS / 2], ms[ROUNDS * 95 / 100], SETS, ROUNDS);
        }
        for (int i = 0; i < SETS; i++) { free(in[i]); CFRelease(out[i]); }
    }
}
int main(int c, char **v) { srandom(11); compare(c > 1 ? (unsigned)atoi(v[1]) : 4000); if (c < 3) timing(); return 0; }
