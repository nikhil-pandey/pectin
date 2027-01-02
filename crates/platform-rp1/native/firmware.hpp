#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin::xhci::host { struct Tuning; }

namespace pectin::rp1 {
struct BoardSettings {
    uint32_t pcie1_speed;
    bool have_rtc_charge;
    uint32_t rtc_charge_uv;
};

static_assert(sizeof(BoardSettings) == 12 && alignof(BoardSettings) == 4);
static_assert(offsetof(BoardSettings, pcie1_speed) == 0 && offsetof(BoardSettings, have_rtc_charge) == 4);
static_assert(offsetof(BoardSettings, rtc_charge_uv) == 8);

extern "C" BoardSettings pectin_rp1_board_settings(firmware::Tree) noexcept;
extern "C" bool pectin_rp1_pcie1_msi(firmware::Tree) noexcept;
extern "C" bool pectin_rp1_eth_interrupt(firmware::Tree) noexcept;
extern "C" unsigned pectin_rp1_usb_interrupts(firmware::Tree, xhci::host::Tuning *) noexcept;

inline bool pcie1Msi(firmware::Tree t) { return pectin_rp1_pcie1_msi(t); }
inline bool ethInterrupt(firmware::Tree t) { return pectin_rp1_eth_interrupt(t); }
} // namespace pectin::rp1

namespace pectin::header {
struct Config;
struct Target;
extern "C" void pectin_rp1_header_discover(firmware::Tree, Target *, Config *) noexcept;
extern "C" void pectin_rp1_reserve(Config *, uint32_t pins) noexcept;
extern "C" void pectin_rp1_resolve(Config *) noexcept;
} // namespace pectin::header
