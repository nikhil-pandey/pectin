#pragma once
#include "firmware_tree.hpp"
#ifdef PECTIN_RUST_RP1
#include "../../crates/platform-rp1/native/firmware.hpp"
#endif

namespace pectin::header {
// A declaration describes board wiring. It is never evidence that a
// peripheral responded. Only direct children of the two supported buses
// are eligible. Copy the first (most specific) compatible before FDT release.
struct Target {
    Target *next;
    char compatible[64];
    uint32_t hz;
    uint8_t address, mode;
    bool spi;
};

struct Declaration {
    firmware::FdtValue compatible, reg, status, frequency;
    bool phase, polarity, unsupported;

    bool decode(bool spi,Target &out) const {
#ifdef PECTIN_RUST_RP1
        return pectin_rp1_target(this, spi, &out);
#else
        using namespace firmware;
        if (unsupported || (status.bytes && !text(status,"ok") && !text(status,"okay")) ||
            reg.size!=4 || !compatible.size || compatible.bytes[compatible.size-1]) return false;
        const auto address=load_be32(reg.bytes);
        if (spi) {
            if (address>1 || frequency.size!=4 || text(compatible,"spidev")) return false;
            out.hz=load_be32(frequency.bytes);
            if (!out.hz) return false;
            out.mode=unsigned(phase) | (unsigned(polarity)<<1);
        } else if (address<8 || address>=0x78) return false;
        for (unsigned i=0;compatible.bytes[i];++i) {
            if (i>=sizeof(out.compatible)-1) return false;
            out.compatible[i]=char(compatible.bytes[i]);
        }
        out.spi=spi;
        out.address=uint8_t(address);
        return out.compatible[0];
#endif
    }
};
#ifdef PECTIN_RUST_RP1
static_assert(sizeof(Declaration) == 72 && alignof(Declaration) == 8);
static_assert(offsetof(Declaration, compatible) == 0 && offsetof(Declaration, reg) == 16);
static_assert(offsetof(Declaration, status) == 32 && offsetof(Declaration, frequency) == 48);
static_assert(offsetof(Declaration, phase) == 64 && offsetof(Declaration, polarity) == 65);
static_assert(offsetof(Declaration, unsupported) == 66);
static_assert(sizeof(Target) == 80 && alignof(Target) == 8);
static_assert(offsetof(Target, next) == 0 && offsetof(Target, compatible) == 8);
static_assert(offsetof(Target, hz) == 72 && offsetof(Target, address) == 76);
static_assert(offsetof(Target, mode) == 77 && offsetof(Target, spi) == 78);
#endif
} // namespace pectin::header
