#pragma once
#include "saved_state.h"

// The EL1 shim receives the full XNU exception frame, including the NEON save area.
struct context {
    arm_saved_state64_t ss;
    uint8_t gap[0x130 - sizeof(arm_saved_state64_t)];
    uint64_t neon_flavor, neon_gap, v[32][2];
    uint32_t fpsr, fpcr;
    uint64_t end;
};
_Static_assert(offsetof(struct context, v) == 0x140 && sizeof(struct context) == 0x350, "arm_context_t");

int pectin_arm64e_el1_shim(arm_saved_state64_t *ss, uint32_t esr);
