// Instructions that the Cortex-A76 lacks. Each check runs in a process of its own, because it can crash.
// xcrun clang -O2 -mcpu=apple-m1 tests/pi/instructions.c -framework Accelerate -o instructions
#define ACCELERATE_NEW_LAPACK
#include <Accelerate/Accelerate.h>
#include <complex.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { Threads = 4, Times = 200000, Calls = 200, Count = 256 };

static double now(void) { return (double)clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
static uint64_t add(void *at, uint64_t value) {
    uint64_t old;
    __asm__ volatile("ldaddal %1, %0, [%2]" : "=r"(old) : "r"(value), "r"(at) : "memory");
    return old;
}
static uint64_t load(const void *at) {
    uint64_t value;
    __asm__ volatile("ldar %0, [%1]" : "=r"(value) : "r"(at) : "memory");
    return value;
}
static void store(void *at, uint64_t value) {
    __asm__ volatile("stlr %0, [%1]" :: "r"(value), "r"(at) : "memory");
}

static uint8_t *page(void) {
    return mmap(0, (size_t)getpagesize(), PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0);
}

static int each_atomic(void) {
    uint8_t *bytes = page();
    for (unsigned at = 1; at < 8; ++at) {
        uint8_t *p = bytes + 16 + at;
        uint64_t old, value = 0x1122334455667788;
        store(p, 5);
        if (load(p) != 5 || add(p, 3) != 5) return 1;
        __asm__ volatile("swpal %1, %0, [%2]" : "=r"(old) : "r"(value), "r"(p) : "memory");
        if (old != 8) return 1;
        old = value;
        __asm__ volatile("casal %0, %1, [%2]" : "+r"(old) : "r"(9ULL), "r"(p) : "memory");
        if (old != value) return 1;
        __asm__ volatile("ldapr %0, [%1]" : "=r"(old) : "r"(p) : "memory");
        if (old != 9) return 1;
        __asm__ volatile("stlur %0, [%1, #-8]" :: "r"(value), "r"(p + 8) : "memory");
        __asm__ volatile("ldapur %0, [%1, #8]" : "=r"(old) : "r"(p - 8) : "memory");
        if (old != value) return 1;
        for (unsigned i = 0; i < 48; ++i)
            if ((i < 16 + at || i >= 24 + at) && bytes[i]) return 1;
        memset(bytes, 0, 48);
    }
    return 0;
}

static void *add_often(void *at) {
    for (unsigned i = 0; i < Times; ++i) add(at, 1);
    return 0;
}
static int threads(void) {
    pthread_t thread[Threads];
    uint8_t *at = page() + 5;
    for (unsigned i = 0; i < Threads; ++i) pthread_create(&thread[i], 0, add_often, at);
    for (unsigned i = 0; i < Threads; ++i) pthread_join(thread[i], 0);
    return load(at) != Threads * Times;
}

// A page that this process shares with its parent until it writes to it.
static uint8_t *shared;
static int copy_on_write(void) { return add(shared + 1, 1) != 41 || load(shared + 1) != 42; }

static int across_16_bytes(void) { return (int)add(page() + 9, 1); }  // SIGBUS, as on a Mac
static int read_only(void) {
    uint8_t *bytes = page();
    mprotect(bytes, (size_t)getpagesize(), PROT_READ);
    if (load(bytes + 1)) return 1;
    return (int)add(bytes + 1, 1);  // SIGBUS too: macOS sends it for the wrong rights
}

static int near(double _Complex a, double _Complex b, double error) { return cabs(a - b) <= error * (1 + cabs(b)); }
static int blas_scale(void) {
    double _Complex x[Count], alpha = 0.5 - 1.25 * I;
    for (int i = 0; i < Count; ++i) x[i] = i - 3 * i * I;
    cblas_zscal(Count, (void *)&alpha, (void *)x, 1);
    for (int i = 0; i < Count; ++i)
        if (!near(x[i], alpha * (i - 3 * i * I), 1e-14)) return 1;
    return 0;
}
static int blas_products(void) {
    enum { Side = 32 };
    static double _Complex a[Side * Side], x[Side], y[Side], alpha = 2 + 1 * I;
    static float _Complex b[Side * Side], u[Side], v[Side], beta = 2 + 1 * I;
    for (int i = 0; i < Side; ++i) {
        x[i] = u[i] = i + 0.5f * I;
        y[i] = v[i] = 3 - i * I;
    }
    cblas_zgeru(CblasColMajor, Side, Side, (void *)&alpha, (void *)x, 1, (void *)y, 1, (void *)a, Side);
    cblas_cgeru(CblasColMajor, Side, Side, (void *)&beta, (void *)u, 1, (void *)v, 1, (void *)b, Side);
    for (int i = 0; i < Side * Side; ++i) {
        const double _Complex want = alpha * x[i % Side] * y[i / Side];
        if (!near(a[i], want, 1e-13) || !near(b[i], want, 1e-5)) return 1;
    }
    return 0;
}

static int check(const char *name, int (*test)(void), int expected_signal) {
    int status;
    fflush(stdout);
    const pid_t child = fork();
    if (!child) _exit(test());
    waitpid(child, &status, 0);
    const int signal = WIFSIGNALED(status) ? WTERMSIG(status) : 0;
    const int passed = signal == expected_signal && (signal || !WEXITSTATUS(status));
    printf("%s  %s", passed ? "PASS" : "FAIL", name);
    if (signal) printf(" (%s)", strsignal(signal));
    puts("");
    return !passed;
}

static int time_atomics(void) {
    uint8_t *bytes = page();
    for (unsigned at = 0; at < 6; at += 5) {
        const double start = now();
        for (unsigned i = 0; i < Times; ++i) add(bytes + at, 1);
        printf("      %.0f ns for an atomic addition at offset %u\n", (now() - start) / Times, at);
    }
    fflush(stdout);
    return 0;
}
static int time_blas(void) {
    static double _Complex x[Count];
    const double _Complex alpha = 0.6 + 0.8 * I;  // absolute value 1, but BLAS can't skip it as it skips 1
    for (int i = 0; i < Count; ++i) x[i] = i + 1;
    const double start = now();
    for (unsigned i = 0; i < Calls; ++i) cblas_zscal(Count, (const void *)&alpha, (void *)x, 1);
    printf("      %.1f ns for each number in cblas_zscal\n", (now() - start) / Calls / Count);
    fflush(stdout);
    return 0;
}

int main(void) {
    int failed = 0;
    shared = page();
    memcpy(shared + 1, &(uint64_t){41}, 8);
    failed += check("every unaligned atomic instruction", each_atomic, 0);
    failed += check("additions from four threads", threads, 0);
    failed += check("copy-on-write memory", copy_on_write, 0);
    failed += shared[1] != 41;
    failed += check("across 16 bytes, must crash", across_16_bytes, SIGBUS);
    failed += check("read-only memory, must crash", read_only, SIGBUS);
    failed += check("cblas_zscal", blas_scale, 0);
    failed += check("cblas_zgeru and cblas_cgeru", blas_products, 0);
    failed += check("time of atomics", time_atomics, 0);
    failed += check("time of BLAS", time_blas, 0);
    printf("%s\n", failed ? "Some checks failed" : "All checks passed");
    return failed != 0;
}
