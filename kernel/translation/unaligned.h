#pragma once
#include <stdint.h>

// FEAT_LSE2: atomic instructions, LDAR, STLR, LDAPR, LDAPUR and STLUR at any address inside 16 aligned bytes.
// The Cortex-A76 raises an alignment fault, and XNU repairs that for Rosetta 2 only. From Project Malum (Cam396).
//
// The access becomes one compare-and-swap of the 8 or 16 bytes around it, through the program's own address.
// Through the direct map, XNU could give the page to someone else before the store.
//
// LDXR and STXR still end with SIGBUS, because the exception clears their reservation.

// Only addresses of the program, never the kernel's.
static inline int is_unaligned_atomic(uint64_t address, uint32_t width) {
    return (address & (width - 1u)) && (address & 15u) + width <= 16u && address < 1ULL << 47;
}

// The CPU ignores the top byte of a program's address.
static inline uint64_t without_tag(uint64_t address) {
    return address >> 55 & 1u ? address : address & ~0ULL >> 8;
}
