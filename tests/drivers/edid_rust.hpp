// SPDX-License-Identifier: MIT
#pragma once
#include "vc_mailbox.hpp"
#include "../../crates/driver-display/native/edid_modes.hpp"

// The descriptor fixtures supply just the payload. Complete the checksum
// each time it changes so the mailbox parser reaches the descriptor list.
inline pectin::mbox::EdidMode read_extension(uint8_t *block, bool first) {
    unsigned sum = 0;
    for (unsigned i = 0; i < 127; ++i) sum += block[i];
    block[127] = static_cast<uint8_t>(0u - sum);
    pectin::mbox::EdidMode mode{};
    pectin::mbox::pectin_display_edid_extension(block, &mode, first);
    return mode;
}
