#pragma once
/* Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
 * See docs/apple-usb.md and third_party/licenses/cam396.txt. */
#include <stdint.h>

namespace pectin::apple_usb {

// Stage 1 maps the PCI window to both adjacent xHCI controllers on RP1.
constexpr uint32_t kUsbOffset = 0x200000u;
constexpr uint32_t kBarSize = 0x100000u;
constexpr uint32_t kFunctions = 2u;
static_assert(kFunctions == 2);

} // namespace pectin::apple_usb
