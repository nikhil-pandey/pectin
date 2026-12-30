#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::apple_usb {

struct Bridge;
struct ConfigSpace;

// apple_usb_bridge.hpp initializes both functions before publishing the bridge.
// All subsequent configuration byte accesses use the Rust bridge, including BAR reads.
// Rust shares the caller-owned storage only until return. The write mask is immutable.
// Adapted from apple_usb_bridge.hpp, copyright (c) 2026 cam396 (MIT).
// See docs/apple-usb.md and third_party/licenses/cam396.txt.
extern "C" uint32_t pectin_usb_config_read(const Bridge *, uint32_t space, uint32_t offset, uint32_t width) noexcept;
extern "C" void pectin_usb_config_write(Bridge *, const ConfigSpace *mask, uint32_t space, uint32_t offset,
                                        uint32_t width, uint32_t value) noexcept;
extern "C" int32_t pectin_usb_controller(const Bridge *, uint32_t device) noexcept;
extern "C" int32_t pectin_usb_controller_for_space(const Bridge *, uint32_t space) noexcept;

// DMA arithmetic from apple_usb_dma.cpp, copyright (c) 2026 cam396 (MIT).
// See docs/apple-usb.md and third_party/licenses/cam396.txt.
struct DmaTransfer { uint64_t offset, remaining; };
struct DmaPages { uint32_t first_bytes, full_pages, last_bytes; };
static_assert(sizeof(DmaTransfer) == 16 && alignof(DmaTransfer) == 8);
static_assert(offsetof(DmaTransfer, offset) == 0 && offsetof(DmaTransfer, remaining) == 8);
static_assert(sizeof(DmaPages) == 12 && alignof(DmaPages) == 4);
static_assert(offsetof(DmaPages, first_bytes) == 0 && offsetof(DmaPages, full_pages) == 4);
static_assert(offsetof(DmaPages, last_bytes) == 8 && sizeof(size_t) == 8 && sizeof(uintptr_t) == 8);

extern "C" DmaTransfer pectin_usb_dma_transfer(uint64_t total, uint64_t offset, uint64_t length) noexcept;
// A descriptor lends its cursor exclusively until return. Standalone ranges pass null.
extern "C" DmaPages pectin_usb_dma_pages(uint64_t physical, uint64_t length, DmaTransfer *) noexcept;
extern "C" size_t pectin_usb_dma_capacity(uintptr_t address, size_t bytes) noexcept;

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
