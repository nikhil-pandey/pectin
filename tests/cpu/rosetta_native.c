// Darwin and Linux executable memory, cache maintenance and SIGILL contexts.
// Only the Rosetta probe owns the page and changes this process's disposition.
#ifdef __linux__
#define _GNU_SOURCE
#endif
#include "x86_float.h"
#ifdef __APPLE__
#include <libkern/OSCacheControl.h>
#include <pthread.h>
#endif
#include <signal.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/ucontext.h>

_Static_assert(X86None == 27 && sizeof(enum x86_operation) == 4, "x86_float.S table");
_Static_assert(FPSR_IOC == 1 && FPSR_IXC == 16, "floating-point flags");
_Static_assert(sizeof(struct float_operands) == 48 && _Alignof(struct float_operands) == 8 &&
               offsetof(struct float_operands, vn) == 16 && offsetof(struct float_operands, vm) == 32 &&
               ROUNDED_NONE == 0 && ROUNDED_TO_VREG == 1 && ROUNDED_TO_WREG == 2,
               "float operands in fast_path.S and float.rs");

enum { page_size = 16384, code_bytes = 1024 };
typedef uint32_t (*Emulate)(uint32_t, uint64_t [32][2], uint32_t);

static struct sigaction previous;
static _Atomic(Emulate) emulate;
static _Atomic(uint32_t *) executable;
static _Atomic unsigned long traps;
_Static_assert(ATOMIC_POINTER_LOCK_FREE == 2 && ATOMIC_LONG_LOCK_FREE == 2, "signal-safe probe state");

static uint32_t handle(uintptr_t pc, void *registers, uint32_t fpcr) {
    uintptr_t start = (uintptr_t)atomic_load(&executable);
    if (!start || pc - start >= code_bytes || pc % 4) _Exit(1);
    atomic_fetch_add(&traps, 1);
    uint32_t flags = atomic_load(&emulate)(*(const uint32_t *)pc, registers, fpcr);
    if (flags > 255) _Exit(1);
    return flags;
}

static void undefined(int number, siginfo_t *info, void *context) {
    (void)number;
    (void)info;
#ifdef __APPLE__
    mcontext_t state = ((ucontext_t *)context)->uc_mcontext;
    state->__ns.__fpsr |= handle(state->__ss.__pc, state->__ns.__v, state->__ns.__fpcr);
    state->__ss.__pc += 4;
#else
    mcontext_t *state = &((ucontext_t *)context)->uc_mcontext;
    struct fpsimd_context *fp = (void *)state->__reserved;
    if (fp->head.magic != FPSIMD_MAGIC) _Exit(1);
    fp->fpsr |= handle(state->pc, fp->vregs, fp->fpcr);
    state->pc += 4;
#endif
}

uint32_t *rosetta_begin(Emulate callback) {
#ifdef __APPLE__
    uint32_t *start = mmap(NULL, page_size, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_ANON | MAP_PRIVATE | MAP_JIT, -1, 0);
#else
    uint32_t *start = mmap(NULL, page_size, PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0);
#endif
    if (start == MAP_FAILED) return NULL;
    atomic_store(&traps, 0);
    atomic_store(&emulate, callback);
    atomic_store(&executable, start);
    struct sigaction action = {.sa_sigaction = undefined, .sa_flags = SA_SIGINFO};
    sigemptyset(&action.sa_mask);
    if (sigaction(SIGILL, &action, &previous)) {
        atomic_store(&executable, NULL);
        munmap(start, page_size);
        return NULL;
    }
    return start;
}

int rosetta_prepare(const uint32_t *words, size_t bytes) {
    uint32_t *start = atomic_load(&executable);
    if (!start || bytes > code_bytes) return -1;
#ifdef __APPLE__
    pthread_jit_write_protect_np(0);
#else
    if (mprotect(start, page_size, PROT_READ | PROT_WRITE)) return -1;
#endif
    memcpy(start, words, bytes);
#ifdef __APPLE__
    pthread_jit_write_protect_np(1);
    sys_icache_invalidate(start, bytes);
#else
    if (mprotect(start, page_size, PROT_READ | PROT_EXEC)) return -1;
    __builtin___clear_cache((char *)start, (char *)start + bytes);
#endif
    return 0;
}

unsigned long rosetta_traps(void) { return atomic_load(&traps); }

void rosetta_end(void) {
    if (sigaction(SIGILL, &previous, NULL)) _Exit(1);
    uint32_t *start = atomic_exchange(&executable, NULL);
    if (munmap(start, page_size)) _Exit(1);
}
