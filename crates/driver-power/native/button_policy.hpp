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

// Read-only pinctrl diagnostics. GPIO_REGS for GPIO20 differs between C0 and D0.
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
inline constexpr uint32_t kHidEventTypeKeyboard = 3;
inline constexpr uint32_t kHidFieldKeyboardUsagePage = 0x30000;
inline constexpr uint32_t kHidFieldKeyboardUsage = 0x30001;
struct HidKeyEvent {
    uint32_t page, usage;
    bool down;
};

enum class Mode : uint32_t { Off = 0, On = 1, Observe = 2 };
inline constexpr uint32_t kDefaultDebounceMs = 50;
inline constexpr uint32_t kMinDebounceMs = 10;
inline constexpr uint32_t kMaxDebounceMs = 200;
inline constexpr uint32_t kDefaultPollMs = 20;
inline constexpr uint32_t kMinPollMs = 5;
inline constexpr uint32_t kMaxPollMs = 25;

enum class Edge : uint8_t { None = 0, Press = 1, Release = 2 };
struct Samples {
    uint64_t debounce_us = uint64_t{kDefaultDebounceMs} * 1000;
    uint64_t candidate_since_us{};
    bool have_sample{}, candidate_pressed{}, armed{};
};
struct PressStats;

extern "C" {
uint32_t pectin_button_gio_reg(uint32_t bank, uint32_t reg) noexcept;
uint32_t pectin_button_pin_fsel(PinFields, uint32_t mux) noexcept;
uint32_t pectin_button_pin_pull(PinFields, uint32_t pull) noexcept;
bool pectin_button_level_is_pressed(uint32_t data) noexcept;
bool pectin_button_line_is_input(uint32_t iodir) noexcept;
bool pectin_button_bus_reads_valid(uint32_t data, uint32_t iodir) noexcept;
bool pectin_button_copy_event_matches(uint32_t type, bool has_matching, uint32_t page, uint32_t usage) noexcept;
HidKeyEvent pectin_button_power_key_event(bool down) noexcept;
Mode pectin_button_parse_mode(bool present, int value) noexcept;
uint32_t pectin_button_clamp_u32(bool present, int value, uint32_t dflt, uint32_t lo, uint32_t hi) noexcept;
void pectin_button_reset(Samples *, uint64_t debounce_us) noexcept;
Edge pectin_button_step(Samples *, bool pressed, uint64_t now_us, bool reported, uint64_t *edge_us) noexcept;
void pectin_button_on_edge(PressStats *, Edge, uint64_t edge_us) noexcept;
}

inline uint32_t gio_reg(uint32_t bank, uint32_t reg) noexcept { return pectin_button_gio_reg(bank, reg); }
inline uint32_t pin_fsel(const PinFields &fields, uint32_t mux) noexcept {
    return pectin_button_pin_fsel(fields, mux);
}
inline uint32_t pin_pull(const PinFields &fields, uint32_t pull) noexcept {
    return pectin_button_pin_pull(fields, pull);
}
inline bool level_is_pressed(uint32_t data) noexcept { return pectin_button_level_is_pressed(data); }
inline bool line_is_input(uint32_t iodir) noexcept { return pectin_button_line_is_input(iodir); }
inline bool bus_reads_valid(uint32_t data, uint32_t iodir) noexcept {
    return pectin_button_bus_reads_valid(data, iodir);
}
inline bool copy_event_matches(uint32_t type, bool has_matching, uint32_t page, uint32_t usage) noexcept {
    return pectin_button_copy_event_matches(type, has_matching, page, usage);
}
inline HidKeyEvent power_key_event(bool down) noexcept { return pectin_button_power_key_event(down); }
inline Mode parse_mode(bool present, int value) noexcept { return pectin_button_parse_mode(present, value); }
inline uint32_t clamp_u32(bool present, int value, uint32_t dflt, uint32_t lo, uint32_t hi) noexcept {
    return pectin_button_clamp_u32(present, value, dflt, lo, hi);
}

struct Debouncer {
    // The work loop lends samples exclusively to Rust. Concurrent copyEvent
    // calls read only this separate flag, which publishes no other data.
    Samples samples{};
    bool reported_pressed{};

    bool reported() const noexcept { return __atomic_load_n(&reported_pressed, __ATOMIC_RELAXED); }

    void reset(uint64_t debounce_us) noexcept {
        pectin_button_reset(&samples, debounce_us);
        __atomic_store_n(&reported_pressed, false, __ATOMIC_RELAXED);
    }

    Edge step(bool pressed, uint64_t now_us, uint64_t *edge_us) noexcept {
        const Edge edge = pectin_button_step(&samples, pressed, now_us, reported(), edge_us);
        if (edge != Edge::None) __atomic_store_n(&reported_pressed, edge == Edge::Press, __ATOMIC_RELAXED);
        return edge;
    }
};

struct PressStats {
    uint32_t presses{};
    uint64_t press_start_us{}, last_hold_ms{};

    void on_edge(Edge edge, uint64_t edge_us) noexcept { pectin_button_on_edge(this, edge, edge_us); }
};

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
