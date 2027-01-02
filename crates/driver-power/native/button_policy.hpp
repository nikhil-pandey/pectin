#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::pwrbtn {

// BCM2712 brcmstb GPIO bank 0, PWR_GPIO on line 20 (active low).
inline constexpr uint64_t kGioBase = 0x107d508500ULL;
inline constexpr uint32_t kGioSize = 0x40;
inline constexpr uint32_t kGioBankStride = 0x20;
inline constexpr uint32_t kGioRegData = 0x04;
inline constexpr uint32_t kGioRegIodir = 0x08;
inline constexpr uint32_t kGioRegEc = 0x0c;
inline constexpr uint32_t kGioRegEi = 0x10;
inline constexpr uint32_t kGioRegMask = 0x14;
inline constexpr uint32_t kGioRegStat = 0x1c;
inline constexpr uint32_t kPwrGpioLine = 20;
inline constexpr uint32_t kPwrGpioBank = kPwrGpioLine / 32;
inline constexpr uint32_t kPwrGpioBit = 1u << (kPwrGpioLine % 32);

// Read-only pinctrl diagnostics. drivers/pinctrl/bcm/pinctrl-bcm2712.c gives
// GPIO_REGS(20, 2, 4, 8, 12) on C0 and GPIO_REGS(20, 1, 4, 5, 2) on D0.
inline constexpr uint64_t kPinctrlBase = 0x107d504100ULL;
inline constexpr uint32_t kPinctrlSize = 0x30;
struct PinFields {
    uint32_t mux_off, mux_shift, pull_off, pull_shift;
};
inline constexpr PinFields kPin20C0{0x08, 16, 0x20, 24};
inline constexpr PinFields kPin20D0{0x04, 16, 0x14, 4};

// AppleVirtualPlatformButtons, macOS 26B131.
inline constexpr uint32_t kHidPageConsumer = 0x0c;
inline constexpr uint32_t kHidUsageConsumerControl = 0x01;
inline constexpr uint32_t kHidUsagePower = 0x30;
inline constexpr uint32_t kHidFieldKeyboardUsagePage = 0x30000;
inline constexpr uint32_t kHidFieldKeyboardUsage = 0x30001;
struct HidKeyEvent {
    uint32_t page, usage;
    bool down, send;
};

enum class Mode : uint32_t { Off = 0, On = 1, Observe = 2 };
inline constexpr uint32_t kDefaultDebounceMs = 50;

enum class Edge : uint8_t { None = 0, Press = 1, Release = 2 };
struct Samples {
    uint64_t debounce_us = uint64_t{kDefaultDebounceMs} * 1000;
    uint64_t candidate_since_us{};
    bool have_sample{}, candidate_pressed{}, armed{};
};
struct PressStats {
    uint32_t presses{};
    uint64_t press_start_us{}, last_hold_ms{};
};

struct Pin {
    uint32_t fsel, pull;
};
struct LineState {
    bool reachable, input, pressed;
};
struct Timing {
    uint32_t debounce_ms, poll_ms;
};
struct Poll {
    uint64_t edge_us;
    HidKeyEvent key;
    Edge edge;
    bool just_armed, pending;
};

extern "C" {
Pin pectin_button_pin(PinFields, uint32_t mux, uint32_t pull) noexcept;
LineState pectin_button_line(uint32_t data, uint32_t iodir) noexcept;
HidKeyEvent pectin_button_copy_event(uint32_t type, bool has_matching, uint32_t page, uint32_t usage,
                                     bool reported) noexcept;
Mode pectin_button_parse_mode(bool present, int value) noexcept;
Timing pectin_button_configure(Samples *, bool has_debounce, int debounce, bool has_poll, int poll) noexcept;
Poll pectin_button_poll(Samples *, PressStats *, uint32_t data, uint64_t now_us, bool reported, Mode mode) noexcept;
}

struct Debouncer {
    // The work loop lends samples and counters exclusively to Rust. Concurrent
    // copyEvent calls read this separate flag, which publishes no other data.
    Samples samples{};
    bool reported_pressed{};

    bool reported() const noexcept { return __atomic_load_n(&reported_pressed, __ATOMIC_RELAXED); }

    Timing configure(bool has_debounce, int debounce, bool has_poll, int poll) noexcept {
        const auto timing = pectin_button_configure(&samples, has_debounce, debounce, has_poll, poll);
        __atomic_store_n(&reported_pressed, false, __ATOMIC_RELAXED);
        return timing;
    }

    Poll poll(PressStats &stats, uint32_t data, uint64_t now_us, Mode mode) noexcept {
        const auto result = pectin_button_poll(&samples, &stats, data, now_us, reported(), mode);
        if (result.edge != Edge::None) __atomic_store_n(&reported_pressed, result.key.down, __ATOMIC_RELAXED);
        return result;
    }
};

// Native register and IOHID constants from the original power button fixture.
static_assert(kGioBase == 0x107d508500ULL && kGioRegData == 0x04 && kGioRegIodir == 0x08);
static_assert(kGioBankStride + kGioRegData == 0x24);
static_assert(kPwrGpioBank == 0 && kPwrGpioBit == (1u << 20));
static_assert(kPin20C0.mux_off == 0x08 && kPin20C0.mux_shift == 16);
static_assert(kPin20C0.pull_off == 0x20 && kPin20C0.pull_shift == 24);
static_assert(kPin20D0.mux_off == 0x04 && kPin20D0.mux_shift == 16);
static_assert(kPin20D0.pull_off == 0x14 && kPin20D0.pull_shift == 4);
static_assert(kHidPageConsumer == 0x0c && kHidUsageConsumerControl == 0x01 && kHidUsagePower == 0x30);
static_assert(kHidFieldKeyboardUsagePage == 0x30000 && kHidFieldKeyboardUsage == 0x30001);
static_assert(kDefaultDebounceMs == 50);

static_assert(sizeof(Pin) == 8 && alignof(Pin) == 4 && offsetof(Pin, pull) == 4);
static_assert(sizeof(LineState) == 3 && alignof(LineState) == 1);
static_assert(offsetof(LineState, input) == 1 && offsetof(LineState, pressed) == 2);
static_assert(sizeof(Timing) == 8 && alignof(Timing) == 4 && offsetof(Timing, poll_ms) == 4);
static_assert(sizeof(Poll) == 24 && alignof(Poll) == 8 && offsetof(Poll, key) == 8);
static_assert(offsetof(Poll, edge) == 20 && offsetof(Poll, just_armed) == 21 && offsetof(Poll, pending) == 22);
static_assert(offsetof(HidKeyEvent, send) == 9);
static_assert(sizeof(int) == 4 && sizeof(Mode) == 4 && alignof(Mode) == 4);
static_assert(sizeof(Edge) == 1 && alignof(Edge) == 1);
static_assert(sizeof(PinFields) == 16 && alignof(PinFields) == 4);
static_assert(offsetof(PinFields, mux_shift) == 4);
static_assert(offsetof(PinFields, pull_off) == 8 && offsetof(PinFields, pull_shift) == 12);
static_assert(sizeof(HidKeyEvent) == 12 && alignof(HidKeyEvent) == 4);
static_assert(offsetof(HidKeyEvent, usage) == 4 && offsetof(HidKeyEvent, down) == 8);
static_assert(sizeof(Samples) == 24 && alignof(Samples) == 8);
static_assert(offsetof(Samples, candidate_since_us) == 8 && offsetof(Samples, have_sample) == 16);
static_assert(offsetof(Samples, candidate_pressed) == 17 && offsetof(Samples, armed) == 18);
static_assert(sizeof(PressStats) == 24 && alignof(PressStats) == 8);
static_assert(offsetof(PressStats, press_start_us) == 8 && offsetof(PressStats, last_hold_ms) == 16);

bool start() noexcept;

} // namespace pectin::pwrbtn
