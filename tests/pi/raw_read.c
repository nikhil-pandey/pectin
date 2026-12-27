// Reads a raw disk into unaligned memory while a second thread writes next to it. Never writes to the disk.
// Choose a range that nothing else writes to, such as part of the BOOT partition.
// xcrun clang -O2 -Wall -Wextra raw_read.c -o raw-read && sudo ./raw-read /dev/rdisk3 <MiB> [rounds]
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { page = 16384, bytes = 65536 };

struct Neighbour {
    volatile uint8_t *before, *after;
    atomic_bool stop;
    unsigned long lost;
};

static void *write_beside(void *context) {
    struct Neighbour *n = context;
    for (uint8_t value = 0; !atomic_load_explicit(&n->stop, memory_order_relaxed); ++value) {
        *n->before = *n->after = value;
        for (int spin = 0; spin < 32; ++spin) __asm__ volatile("" ::: "memory");
        n->lost += *n->before != value || *n->after != value;
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s /dev/rdiskN <MiB from the start> [rounds]\n", argv[0]);
        return 2;
    }
    const off_t from = (off_t)strtoull(argv[2], NULL, 0) << 20;
    const unsigned rounds = argc > 3 ? (unsigned)strtoul(argv[3], NULL, 0) : 2000;
    const int disk = open(argv[1], O_RDONLY);
    if (disk < 0) { perror(argv[1]); return 2; }

    uint8_t *expected, *again, *area;
    if (posix_memalign((void **)&expected, page, bytes) || posix_memalign((void **)&again, page, bytes) ||
        posix_memalign((void **)&area, page, bytes + 2 * page)) return 2;
    if (pread(disk, expected, bytes, from) != bytes) { perror("reference read"); return 2; }

    // The first three share no cache line. The last four aren't on a 4-byte boundary either.
    static const unsigned starts[] = {0, 64, 512, 4, 32, 60, 2052, 1, 2, 2050, 4095};
    int failed = 0;
    for (unsigned i = 0; i < sizeof starts / sizeof *starts; ++i) {
        uint8_t *buffer = area + page + starts[i];
        struct Neighbour n = {.before = buffer - 1, .after = buffer + bytes};
        pthread_t thread;
        if (pthread_create(&thread, NULL, write_beside, &n)) return 2;
        unsigned damaged = 0, errors = 0, first = 0;
        int reason = 0;
        for (unsigned round = 0; round < rounds; ++round) {
            // Bytes that the disk didn't deliver always differ from the expected ones.
            for (unsigned b = 0; b < bytes; ++b) buffer[b] = (uint8_t)~expected[b];
            if (pread(disk, buffer, bytes, from) != bytes) {
                reason = errno;
                if (++errors == 10) break;
                continue;
            }
            if (!memcmp(buffer, expected, bytes)) continue;
            if (!damaged++) while (buffer[first] == expected[first]) ++first;
        }
        atomic_store(&n.stop, true);
        pthread_join(thread, NULL);
        printf("start %4u: %u of %u reads damaged", starts[i], damaged, rounds);
        if (damaged) printf(", first at byte %u", first);
        if (errors) printf(", %u failed (%s)", errors, strerror(reason));
        if (n.lost) printf(", %lu writes beside the buffer lost", n.lost);
        putchar('\n');
        failed |= damaged || errors || n.lost;
    }
    if (pread(disk, again, bytes, from) != bytes || memcmp(again, expected, bytes)) {
        puts("The range changed during the test. Choose another one.");
        return 2;
    }
    puts(failed ? "FAIL" : "PASS");
    return failed;
}
