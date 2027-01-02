// Keep SIGILL recovery entirely on the native side of the Rust test boundary.
#include "complex_float.h"
#include <setjmp.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <sys/ucontext.h>

_Static_assert(ComplexNone == 0 && ComplexMultiply == 1 && ComplexMultiplyElement == 2 && ComplexAdd == 3 &&
               WidenMultiply == 4 && WidenMultiplyElement == 5 && sizeof(enum complex_operation) == 4 &&
               VectorMultiplyAdd == 0 && VectorAdd == 1 && sizeof(enum vector_operation) == 4,
               "operation discriminants in complex.rs");

struct state { uint64_t v[6], fpsr, fpcr; };
void complex_execute(const uint32_t *entry, struct state *state);

static struct state snapshot;
static sigjmp_buf undefined;
static _Atomic(const uint32_t *) probing;
_Static_assert(ATOMIC_POINTER_LOCK_FREE == 2, "the signal handler needs a lock-free address check");

static void on_undefined(int signal, siginfo_t *info, void *context) {
    const uint32_t *entry = atomic_load(&probing);
    mcontext_t state = ((ucontext_t *)context)->uc_mcontext;
    // A SIGILL anywhere else, including on a harness thread, is a test failure.
    // complex_execute keeps this probe's private register snapshot in X10.
    if (!entry || info->si_code == SI_USER || state->__ss.__pc != (uintptr_t)entry ||
        state->__ss.__x[10] != (uintptr_t)&snapshot) _Exit(128 + signal);
    siglongjmp(undefined, 1);
}

// Only the complex workload probes these entries. sigsetjmp saves its signal
// mask. On a trap the branch back here skips complex_execute's FPCR restore.
__attribute__((noinline)) int complex_runs(const uint32_t *entry) {
    snapshot = (struct state){0};
    struct sigaction previous, action = {.sa_sigaction = on_undefined, .sa_flags = SA_SIGINFO};
    sigemptyset(&action.sa_mask);
    uint64_t fpcr, fpsr;
    __asm__ volatile("mrs %0, fpcr\nmrs %1, fpsr" : "=r"(fpcr), "=r"(fpsr));
    if (sigaction(SIGILL, &action, &previous)) return -1;
    int ran;
    if (sigsetjmp(undefined, 1)) {
        ran = 0;
    } else {
        atomic_store(&probing, entry);
        complex_execute(entry, &snapshot);
        ran = 1;
    }
    atomic_store(&probing, NULL);
    __asm__ volatile("msr fpcr, %0\nmsr fpsr, %1" : : "r"(fpcr), "r"(fpsr));
    if (sigaction(SIGILL, &previous, NULL)) _Exit(1);
    return ran;
}
