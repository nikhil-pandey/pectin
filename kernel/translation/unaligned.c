// The emulation described in unaligned.h.
#include "saved_state.h"
#include "scalar.h"
#include "unaligned.h"

// 16 aligned bytes if pair, 8 otherwise. Return 0, or EFAULT if the program may not do this access.
uint32_t user_read(uint64_t address, uint64_t value[2], uint32_t pair);
// old is compared and receives what was there.
uint32_t user_swap(uint64_t address, uint64_t old[2], const uint64_t value[2], uint32_t pair);

// XNU 26B131, see el1.py. xnu_user_abort resolves the fault and returns, or sends the signal and does not.
int xnu_copyin(uint64_t user, void *kernel, uint64_t bytes);
int xnu_alignment_fault(arm_saved_state64_t *ss, int *result);
void xnu_user_abort(arm_saved_state64_t *ss, uint64_t esr, uint64_t address, uint32_t status, uint32_t protection);

enum atomic_operation {
    AtomicAdd, AtomicClear, AtomicXor, AtomicSet,  // the opc field of LDADD and similar
    AtomicSignedMax, AtomicSignedMin, AtomicMax, AtomicMin,
    AtomicSwap, AtomicCompareSwap, AtomicStore, AtomicLoad
};

struct atomic_access {
    enum atomic_operation operation;
    uint32_t width;
    uint32_t operand;      // register. Compare and swap: the expected value, replaced by the old one
    uint32_t result;       // register. Compare and swap: the new value
    uint32_t sign_extend;  // 0, or the opc field of LDAPURS: 2 to 64 bits, 3 to 32
    uint64_t address;
};

static inline int decode_atomic(const arm_saved_state64_t *ss, uint32_t w, struct atomic_access *access) {
    const uint32_t opc = (w >> 22) & 3u;
    int64_t offset = 0;
    access->width = 1u << (w >> 30);
    access->operand = (w >> 16) & 31u;
    access->result = w & 31u;
    access->sign_extend = 0;
    if ((w & 0x3f208c00u) == 0x38200000u) {
        access->operation = (enum atomic_operation)((w >> 12) & 7u);
    } else if ((w & 0x3f20fc00u) == 0x38208000u) {
        access->operation = AtomicSwap;
    } else if ((w & 0x3fa07c00u) == 0x08a07c00u) {
        access->operation = AtomicCompareSwap;
    } else if ((w & 0x3ffffc00u) == 0x089ffc00u) {  // STLR
        access->operation = AtomicStore;
    } else if ((w & 0x3ffffc00u) == 0x08dffc00u || (w & 0x3ffffc00u) == 0x38bfc000u) {  // LDAR, LDAPR
        access->operation = AtomicLoad;
    } else if ((w & 0x3f200c00u) == 0x19000000u && !(opc >= 2u && (w >> 30) + opc >= 5u)) {  // STLUR, LDAPUR
        access->operation = opc ? AtomicLoad : AtomicStore;
        access->sign_extend = opc >= 2u ? opc : 0u;
        offset = (int64_t)((w >> 12 & 511u) ^ 256u) - 256;
    } else {
        return 0;
    }
    if (access->operation == AtomicStore) access->operand = access->result;
    access->address = without_tag(get_reg_sp(ss, (w >> 5) & 31u) + (uint64_t)offset);
    return 1;
}

static inline uint64_t atomic_result(enum atomic_operation operation, uint32_t width, uint64_t old,
                                     uint64_t operand, uint64_t swap) {
    const uint32_t unused = 64u - 8u * width;  // compare at the top of the register, where the sign is
    const uint64_t a = old << unused, b = operand << unused;
    switch (operation) {
    case AtomicAdd: return old + operand;
    case AtomicClear: return old & ~operand;
    case AtomicXor: return old ^ operand;
    case AtomicSet: return old | operand;
    case AtomicSignedMax: return (int64_t)a > (int64_t)b ? old : operand;
    case AtomicSignedMin: return (int64_t)a < (int64_t)b ? old : operand;
    case AtomicMax: return a > b ? old : operand;
    case AtomicMin: return a < b ? old : operand;
    case AtomicCompareSwap: return a == b ? swap : old;
    case AtomicLoad: return old;
    default: return operand;
    }
}

static inline uint64_t get_bytes(const uint64_t v[2], uint32_t at, uint32_t width) {
    uint64_t value = 0;
    while (width--) value = value << 8 | ((const uint8_t *)v)[at + width];
    return value;
}

static inline void set_bytes(uint64_t v[2], uint32_t at, uint32_t width, uint64_t value) {
    for (; width--; value >>= 8) ((uint8_t *)v)[at++] = (uint8_t)value;
}

// Mapped for this access and normal write-back memory. A compare-and-swap of other memory can end in an
// external abort.
static inline int is_usable(uint64_t par) {
    return !(par & 1u) && par >> 56 == 0xffu;
}

#define PAN(value) __asm__ volatile("msr pan, #" #value ::: "memory")
#define ATOMIC_TRIES 64u  // under contention, then back to EL0, where the thread can be stopped

#ifndef BEFORE_SWAP  // tests/cpu/emulation.c changes the page here
#define BEFORE_SWAP()
#endif

// Returns 1 and the old value, or 0 to run the instruction again.
static int do_atomic(const struct atomic_access *access, uint64_t operand, uint64_t swap, uint64_t *old) {
    const uint32_t pair = (access->address & 7u) + access->width > 8u, load = access->operation == AtomicLoad;
    const uint64_t base = access->address & (pair ? ~15ULL : ~7ULL);
    const uint32_t at = (uint32_t)(access->address - base);
    uint64_t before[2], now[2];
    PAN(0);
    const uint32_t fault = user_read(base, before, pair);
    PAN(1);
    if (fault) return 0;
    for (unsigned i = 0; i < ATOMIC_TRIES; ++i) {
        *old = get_bytes(before, at, access->width);
        if (load && !pair) return 1;  // one LDAR
        const int writable = is_usable(at_el0(access->address, 1));
        if (!writable && !load) return 0;
        uint64_t value[2] = {before[0], before[1]};
        set_bytes(value, at, access->width,
                  atomic_result(access->operation, access->width, *old, operand, swap));
        now[0] = before[0];
        now[1] = before[1];
        BEFORE_SWAP();
        // This CPU can read 16 bytes in one step only if it may also write them. In read-only memory, take
        // two equal reads. They miss a change that was undone in between.
        PAN(0);
        const uint32_t failed = writable ? user_swap(base, now, value, pair) : user_read(base, now, pair);
        PAN(1);
        if (failed) return 0;
        if (now[0] == before[0] && now[1] == before[1]) return 1;
        before[0] = now[0];
        before[1] = now[1];
    }
    return 0;
}

// Replaces XNU's handle_alignment_fault_from_user, with interrupts on. 0 returns to the program, at ss->pc.
int platform_alignment_fault(arm_saved_state64_t *ss, int *result) {
    struct atomic_access access;
    uint32_t w;
    if (ss->flavor != ARM_SAVED_STATE64 || (ss->cpsr & 0x1fu) || is_translated(current_thread()) ||
        xnu_copyin(ss->pc, &w, sizeof w) || !decode_atomic(ss, w, &access) ||
        !is_unaligned_atomic(access.address, access.width))
        return xnu_alignment_fault(ss, result);

    const uint32_t store = access.operation != AtomicLoad;
    const uint64_t par = at_el0(access.address, (int)store);
    if (par & 1u) {
        // The alignment fault comes first. Now report what an Apple chip would have: a page that is missing,
        // read-only or copy-on-write.
        (void)raise_el0_dabt(ss, access.address, par, store);
        xnu_user_abort(ss, ss->esr, access.address, ss->esr & 0x3fu, store ? 3u : 1u);
        return 0;
    }
    if (!is_usable(par)) return xnu_alignment_fault(ss, result);

    uint64_t old;
    if (!do_atomic(&access, get_reg(ss, access.operand), get_reg(ss, access.result), &old)) return 0;
    if (access.sign_extend) old = extend_load(old, access.width, access.sign_extend);
    if (access.operation == AtomicCompareSwap) set_reg(ss, access.operand, old);
    else if (access.operation != AtomicStore) set_reg(ss, access.result, old);
    ss->pc += 4;
    return 0;
}
