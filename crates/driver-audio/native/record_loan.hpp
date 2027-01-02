// SPDX-License-Identifier: MIT
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::restoration {

// The display lock protects the Rust loan and both nine-word snapshots.
struct Loan {
    uint8_t state;
    bool original_enabled, expected_enabled;
    uint32_t token;
    uint32_t original[9], expected[9];
};

static_assert(sizeof(Loan) == 80 && alignof(Loan) == 4);
static_assert(offsetof(Loan, original_enabled) == 1 && offsetof(Loan, expected_enabled) == 2);
static_assert(offsetof(Loan, token) == 4 && offsetof(Loan, original) == 8 && offsetof(Loan, expected) == 44);

extern "C" {
bool pectin_audio_pending(const Loan *) noexcept;
bool pectin_audio_capture(Loan *, uint32_t token, const uint32_t (&original)[9], bool enabled) noexcept;
bool pectin_audio_note_missing(Loan *, uint32_t token) noexcept;
bool pectin_audio_matches(const Loan *, uint32_t token, const uint32_t (&observed)[9], bool enabled) noexcept;
bool pectin_audio_original_enabled(const Loan *, uint32_t token) noexcept;
bool pectin_audio_saved(const Loan *, uint32_t token, uint32_t (&out)[9]) noexcept;
bool pectin_audio_report_word(Loan *, uint32_t token, size_t index, uint32_t value) noexcept;
bool pectin_audio_report_enabled(Loan *, uint32_t token, bool enabled) noexcept;
bool pectin_audio_finish(Loan *, uint32_t token, const uint32_t (&observed)[9], bool enabled) noexcept;
bool pectin_audio_finish_missing(Loan *, uint32_t token, bool independently_enabled) noexcept;
bool pectin_audio_retire_if_changed(Loan *, uint32_t current_token) noexcept;
}

} // namespace pectin::restoration
