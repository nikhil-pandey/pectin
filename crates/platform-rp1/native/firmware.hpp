#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin::rp1 {
extern "C" bool pectin_rp1_pcie1_msi(firmware::Tree) noexcept;
extern "C" bool pectin_rp1_eth_interrupt(firmware::Tree) noexcept;
extern "C" unsigned pectin_rp1_usb_interrupts(firmware::Tree) noexcept;

inline bool pcie1Msi(firmware::Tree t) { return pectin_rp1_pcie1_msi(t); }
inline bool ethInterrupt(firmware::Tree t) { return pectin_rp1_eth_interrupt(t); }
inline unsigned usbInterrupts(firmware::Tree t) { return pectin_rp1_usb_interrupts(t); }
} // namespace pectin::rp1

namespace pectin::header {
struct Config;
struct Target;
extern "C" void pectin_rp1_header_discover(firmware::Tree, bool console, Target *, Config *) noexcept;
extern "C" void pectin_rp1_reserve(Config *, uint32_t pins) noexcept;
extern "C" void pectin_rp1_resolve(Config *) noexcept;
} // namespace pectin::header
