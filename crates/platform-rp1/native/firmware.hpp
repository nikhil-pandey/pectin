#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin::rp1 {
extern "C" bool pectin_rp1_supports_msi(firmware::TreeView) noexcept;
extern "C" bool pectin_rp1_pcie1_msi(firmware::TreeView) noexcept;
extern "C" bool pectin_rp1_eth_interrupt(firmware::TreeView) noexcept;
extern "C" unsigned pectin_rp1_usb_interrupts(firmware::TreeView) noexcept;

inline bool supportsMsi(firmware::Tree t) { return pectin_rp1_supports_msi(firmware::view(t)); }
inline bool pcie1Msi(firmware::Tree t) { return pectin_rp1_pcie1_msi(firmware::view(t)); }
inline bool ethInterrupt(firmware::Tree t) { return pectin_rp1_eth_interrupt(firmware::view(t)); }
inline unsigned usbInterrupts(firmware::Tree t) { return pectin_rp1_usb_interrupts(firmware::view(t)); }
} // namespace pectin::rp1

namespace pectin::header {
struct Config;
struct Declaration;
struct Target;
extern "C" bool pectin_rp1_target(const Declaration *, bool spi, Target *) noexcept;
extern "C" void pectin_rp1_header_discover(firmware::TreeView, bool console, Target *, Config *) noexcept;
extern "C" void pectin_rp1_reserve(Config *, uint32_t pins) noexcept;
extern "C" void pectin_rp1_resolve(Config *) noexcept;
} // namespace pectin::header
