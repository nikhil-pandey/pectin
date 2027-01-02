#pragma once
#include <stddef.h>
#include <stdint.h>

// A thread's saved state in 26B131, and what the emulation needs around it.
typedef struct {
    uint32_t flavor;
    uint32_t count;
    uint64_t x[31];
    uint64_t sp;
    uint64_t pc;
    uint32_t cpsr;
    uint32_t pad;
    uint64_t far;
    uint32_t esr;
} __attribute__((packed)) arm_saved_state64_t;
#define ARM_SAVED_STATE64 0x15u

_Static_assert(offsetof(arm_saved_state64_t, pc) == 0x108, "instruction pointer");
_Static_assert(offsetof(arm_saved_state64_t, far) == 0x118, "fault address");
_Static_assert(offsetof(arm_saved_state64_t, esr) == 0x120, "exception syndrome");

/* PAR_EL1 is not saved across an interrupt or a thread switch, so one between AT and MRS can leave
 * another translation's result here: a spurious SIGILL, or the wrong page. Mask IRQ and FIQ. */
#define AT_PAR(op, par, va) do { uint64_t _daif; __asm__ volatile( \
        "mrs %1, daif\nmsr daifset, #3\nat " op ", %2\nisb\nmrs %0, par_el1\nmsr daif, %1\n" \
        : "=&r"(par), "=&r"(_daif) : "r"((uint64_t)(va)) : "memory"); } while (0)

/* Shim return codes understood by the sleh_synchronous hook trampoline. */
#define SHIM_HANDLED 0    /* state updated; return to EL0 */
#define SHIM_UNHANDLED 1  /* continue normal EC=0 dispatch (SIGILL) */
#define SHIM_DATA_ABORT 2 /* ss->esr/ss->far now describe an EL0 data abort; dispatch it */

/* AT S1E0R / S1E0W probe. Returns raw PAR_EL1 (bit 0 set = translation failed). */
static inline uint64_t at_el0(uint64_t va, int write) {
    uint64_t par = 1;
    if (write) {
        AT_PAR("s1e0w", par, va);
    } else {
        AT_PAR("s1e0r", par, va);
    }
    return par;
}

#define ALIGNMENT_FAULT 0x21u /* DFSC */

/* Offset in the 26B131 thread structure */
#define THREAD_TRANSLATED_OFF      0x120u  /* bit 0: the thread runs x86_64 code (Rosetta 2) */

static inline uint64_t current_thread(void) {
    uint64_t thread;
    __asm__ volatile("mrs %0, tpidr_el1" : "=r"(thread));
    return thread;
}
