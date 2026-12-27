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

// Register 31 is the stack pointer for addressing and zero for data.
static inline uint64_t get_reg(const arm_saved_state64_t *ss, unsigned r) {
    return r == 31 ? 0 : ss->x[r];
}
static inline uint64_t get_reg_sp(const arm_saved_state64_t *ss, unsigned r) {
    return r == 31 ? ss->sp : ss->x[r];
}
static inline void set_reg(arm_saved_state64_t *ss, unsigned r, uint64_t value) {
    if (r != 31) ss->x[r] = value;
}
static inline void set_reg_sp(arm_saved_state64_t *ss, unsigned r, uint64_t value) {
    if (r == 31) ss->sp = value;
    else ss->x[r] = value;
}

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

/* Turn a failed EL0 access into the data abort the hardware would have raised, so XNU's
 * normal user-abort path runs vm_fault (demand paging, COW) or delivers SIGSEGV/SIGBUS.
 * After a successful fault the instruction re-executes, traps again and is emulated. */
static inline int raise_el0_dabt(arm_saved_state64_t *ss, uint64_t va, uint64_t par, uint32_t wnr) {
    uint32_t fsc = (uint32_t)((par >> 1) & 0x3fu); /* PAR_EL1.FST == ESR DFSC encoding */
    ss->far = va;
    ss->esr = (0x24u << 26) | (1u << 25) | ((wnr & 1u) << 6) | fsc; /* EC=DABT_EL0, IL=1 */
    return SHIM_DATA_ABORT;
}

/* Offset in the 26B131 thread structure */
#define THREAD_TRANSLATED_OFF      0x120u  /* bit 0: the thread runs x86_64 code (Rosetta 2) */

static inline uint64_t current_thread(void) {
    uint64_t thread;
    __asm__ volatile("mrs %0, tpidr_el1" : "=r"(thread));
    return thread;
}

static inline int is_translated(uint64_t thread) {
    return (*(const volatile uint64_t *)(thread + THREAD_TRANSLATED_OFF) & 1ULL) != 0ULL;
}
