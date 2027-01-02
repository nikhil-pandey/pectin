#pragma once
#include "vma2_kpi.hpp"
#include "header_config.hpp"
#include "../../crates/driver-gpio/native/pin_policy.hpp"
#include "rp1_msi.hpp"

namespace pectin::header {
constexpr uint32_t bit(unsigned n) { return n < pinCount ? 1u << n : 0; }

struct Bank {
    MmioRegion control, pads, rio;

    // The startup path maps the complete Bank 0 control and RIO windows
    // (0x4000 each) and pads (0x80) before creating any register views.
    PinRegisters registers() const noexcept {
        return {&control, &pads, &rio,
                [](const void *region, uint32_t offset) noexcept {
                    return static_cast<const MmioRegion *>(region)->rd32(offset);
                },
                [](const void *region, uint32_t offset, uint32_t value) noexcept {
                    static_cast<const MmioRegion *>(region)->wr32(offset, value);
                }};
    }

    void mux(unsigned n, unsigned function, unsigned bias, bool output=false, bool high=false,
             bool fast=false) {
        auto io = registers();
        pectin_gpio_mux_pin(&io, n, function, bias, output, high, fast);
    }

    // Single register accesses for RP1Read, RP1Write and the SPI chip select.
    unsigned read(unsigned n) const { return (control.rd32(8*n) >> 17) & 1; }
    void set(unsigned n, bool high) { rio.wr32(high ? 0x2000 : 0x3000, bit(n)); }
};

extern "C" bool pectin_header_route(IOService *, uint32_t *, uint32_t, IOInterruptHandlerFn, void *) noexcept;
extern "C" void pectin_header_acknowledge(uint32_t) noexcept;
struct Interrupts {
    IOService *nub;
    uint32_t enabled;
    bool prepare(uint64_t base);
    bool route(unsigned vector, IOInterruptHandlerFn handler, void *argument) {
        return pectin_header_route(nub, &enabled, vector, handler, argument);
    }
    void acknowledge(unsigned vector) { pectin_header_acknowledge(vector); }
};
struct Service {
    IOService *node;
    CustomMetaClass type;
};
struct Bus {
    MmioRegion io;
    IOSimpleLock *lock;
    bool pending;
};
static_assert(sizeof(Bus) == 32 && alignof(Bus) == 8);
static_assert(offsetof(Bus, io) == 0 && offsetof(Bus, lock) == 16 && offsetof(Bus, pending) == 24);
struct Controller {
    Interrupts irq;
    IOSimpleLock *edgeLock;
    uint32_t watched;
    struct Events { uint32_t rising,falling; } events[pinCount];
    Bank bank;
    Config config;
    IOLock *lock;
    Claims claims;
    Bus wire, ssi;
    MmioRegion clocks;
    Service gpio, i2c, spi;
    CustomMetaClass clientClass, peripheralClass;
    uint64_t *clientMethods;
    uint32_t clientBytes;
};
extern Controller *board;
} // namespace pectin::header
