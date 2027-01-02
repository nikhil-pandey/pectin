#pragma once
#include "firmware_tree.hpp"
#include "rp1_msi.hpp"

namespace pectin::rp1 {
inline constexpr const char *usbNodes[2] = {"/axi/pcie@1000120000/rp1/usb@200000",
                                             "/axi/pcie@1000120000/rp1/usb@300000"};
} // namespace pectin::rp1

#include "../../crates/platform-rp1/native/firmware.hpp"
