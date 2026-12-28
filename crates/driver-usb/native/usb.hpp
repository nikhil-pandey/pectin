#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::apple_usb {

struct PciAddress {
    uint32_t bus, dev, fn, reg;
};

struct PciAccess {
    uint32_t count, value;
};

static_assert(sizeof(PciAddress) == 16 && alignof(PciAddress) == 4);
static_assert(offsetof(PciAddress, bus) == 0 && offsetof(PciAddress, dev) == 4);
static_assert(offsetof(PciAddress, fn) == 8 && offsetof(PciAddress, reg) == 12);
static_assert(sizeof(PciAccess) == 8 && alignof(PciAccess) == 4);
static_assert(offsetof(PciAccess, count) == 0 && offsetof(PciAccess, value) == 4);

extern "C" PciAddress pectin_usb_decode(uint32_t space, uint32_t offset) noexcept;
extern "C" bool pectin_usb_function_valid(PciAddress address) noexcept;
extern "C" PciAccess pectin_usb_config_access(bool present, uint32_t reg, uint32_t width) noexcept;
extern "C" uint32_t pectin_usb_config_read(uint32_t value, uint8_t byte, uint8_t index) noexcept;
extern "C" uint8_t pectin_usb_config_write(uint8_t byte, uint8_t mask, uint32_t value, uint8_t index) noexcept;
extern "C" int32_t pectin_usb_controller(uint32_t bar) noexcept;

// The bridge is shared between PCI callbacks. Keep each byte load and store
// in native order and pass only values to Rust. A missing function has count zero.
// Adapted from apple_usb_bridge.hpp, copyright (c) 2026 cam396 (MIT).
// See docs/apple-usb.md and third_party/licenses/cam396.txt.
inline uint32_t config_read(const uint8_t *config, uint32_t reg, uint32_t width) noexcept {
    const auto access = pectin_usb_config_access(config != nullptr, reg, width);
    uint32_t value = access.value;
    for (uint8_t i = 0; i < access.count; ++i)
        value = pectin_usb_config_read(value, config[reg + i], i);
    return value;
}

inline void config_write(uint8_t *config, const uint8_t *mask, uint32_t reg,
                         uint32_t width, uint32_t value) noexcept {
    const auto access = pectin_usb_config_access(config != nullptr, reg, width);
    for (uint8_t i = 0; i < access.count; ++i) {
        const uint8_t m = mask[reg + i];
        config[reg + i] = pectin_usb_config_write(config[reg + i], m, value, i);
    }
}

} // namespace pectin::apple_usb

namespace pectin::xhci::host {

extern "C" bool pectin_usb_valid(uint32_t operational, uint32_t version) noexcept;
extern "C" bool pectin_usb_dwc3(uint32_t synopsys) noexcept;

struct Capabilities {
    uint32_t operational, version, synopsys, runtime, interrupters;
    bool valid() const { return pectin_usb_valid(operational, version); }
    bool dwc3() const { return pectin_usb_dwc3(synopsys); }
};

struct Tuning {
    uint8_t pipe_limit, tx_burst, tx_packets;
    bool rx_detect_p3_off, nak_fs, park_ss, park_hs, park_fsls;
};

struct Callbacks {
    void *context;
    uint32_t (*read)(void *, uint32_t) noexcept;
    void (*write)(void *, uint32_t, uint32_t) noexcept;
    uint32_t operational;
};

static_assert(sizeof(Capabilities) == 20 && alignof(Capabilities) == 4);
static_assert(offsetof(Capabilities, operational) == 0 && offsetof(Capabilities, version) == 4);
static_assert(offsetof(Capabilities, synopsys) == 8 && offsetof(Capabilities, runtime) == 12);
static_assert(offsetof(Capabilities, interrupters) == 16);
static_assert(sizeof(Tuning) == 8 && alignof(Tuning) == 1);
static_assert(offsetof(Tuning, pipe_limit) == 0 && offsetof(Tuning, tx_burst) == 1);
static_assert(offsetof(Tuning, tx_packets) == 2 && offsetof(Tuning, rx_detect_p3_off) == 3);
static_assert(offsetof(Tuning, nak_fs) == 4 && offsetof(Tuning, park_ss) == 5);
static_assert(offsetof(Tuning, park_hs) == 6 && offsetof(Tuning, park_fsls) == 7);
static_assert(sizeof(Callbacks) == 32 && alignof(Callbacks) == 8);
static_assert(offsetof(Callbacks, context) == 0 && offsetof(Callbacks, read) == 8);
static_assert(offsetof(Callbacks, write) == 16 && offsetof(Callbacks, operational) == 24);

extern "C" Capabilities pectin_usb_probe(const Callbacks *, Tuning) noexcept;
extern "C" bool pectin_usb_prepare_handoff(const Callbacks *, const void *delay,
                                            void (*wait)(const void *, uint32_t) noexcept) noexcept;

// Bring-up owns the controller's 64 KiB mapping. Both calls complete
// synchronously while the native IO and delay objects are live.
template <class IO> Callbacks callbacks(IO &io, uint32_t operational) {
    return {
        &io,
        [](void *ctx, uint32_t reg) noexcept -> uint32_t { return static_cast<IO *>(ctx)->rd32(reg); },
        [](void *ctx, uint32_t reg, uint32_t value) noexcept { static_cast<IO *>(ctx)->wr32(reg, value); },
        operational,
    };
}

template <class IO> Capabilities probe(IO &io, const Tuning &tuning = {}) {
    const auto regs = callbacks(io, 0);
    return pectin_usb_probe(&regs, tuning);
}

template <class IO, class Delay> struct Controller {
    IO &io;
    const Capabilities &caps;
    Delay delay;

    bool prepareHandoff() const {
        const auto regs = callbacks(io, caps.operational);
        return pectin_usb_prepare_handoff(&regs, &delay, [](const void *ctx, uint32_t us) noexcept {
            (*static_cast<const Delay *>(ctx))(us);
        });
    }
};

} // namespace pectin::xhci::host
