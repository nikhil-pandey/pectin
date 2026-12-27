/* Test-only bitpack helpers for Mesa's generated V3D 7.1 packet reference.
 * The driver supplies LOD clamps as exact multiples of 1/256 and leaves the
 * signed fixed-point bias at zero. */
#pragma once
#include <assert.h>
#include <stdint.h>

static inline uint64_t
util_bitpack_uint(uint64_t value, uint32_t start, uint32_t end)
{
   assert(value < (UINT64_C(1) << (end - start + 1)));
   return value << start;
}

static inline uint64_t
util_bitpack_ufixed(float value, uint32_t start, uint32_t end, uint32_t fraction)
{
   const float scaled = value * (1u << fraction);
   assert(scaled >= 0 && scaled == (uint32_t)scaled);
   return util_bitpack_uint((uint32_t)scaled, start, end);
}

static inline uint64_t
util_bitpack_sfixed(float value, uint32_t start, uint32_t end, uint32_t fraction)
{
   assert(value == 0);
   return 0;
}
