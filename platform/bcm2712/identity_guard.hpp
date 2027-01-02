#pragma once
#include <stdint.h>

// Identity only. No inference of DMA isolation or clock state from FDT.
namespace pectin::hevc {
constexpr uint64_t codec_base=0x1000800000ull;
constexpr uint32_t version_offset=60;
// Linux pisp_be_probe plus two matching, read-only samples. No interrupt ack.
constexpr bool isp_idle(uint32_t v,uint32_t b1,uint32_t s1,uint32_t b2,uint32_t s2) noexcept {
    return (v&~15u)==0x02252700u && !s1 && !s2 && b1==b2 && ((b1>>8)&255u)==(b1&255u);
}
static_assert((version_offset&3)==0 && version_offset+4<=65536);
} // namespace pectin::hevc
