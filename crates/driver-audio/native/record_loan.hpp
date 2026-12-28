// SPDX-License-Identifier: MIT
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::restoration {

struct Loan {
    uint8_t state;
    bool original_enabled, expected_enabled;
    uint32_t token;
};

static_assert(sizeof(Loan) == 8 && alignof(Loan) == 4);
static_assert(offsetof(Loan, original_enabled) == 1 && offsetof(Loan, expected_enabled) == 2);
static_assert(offsetof(Loan, token) == 4);

extern "C" {
bool pectin_audio_pending(Loan) noexcept;
bool pectin_audio_capture(Loan *, uint32_t token, bool enabled) noexcept;
bool pectin_audio_note_missing(Loan *, uint32_t token) noexcept;
bool pectin_audio_matches(Loan, uint32_t token, bool enabled, bool same_words) noexcept;
bool pectin_audio_original_enabled(Loan, uint32_t token) noexcept;
bool pectin_audio_saved(Loan, uint32_t token) noexcept;
bool pectin_audio_report_word(Loan, uint32_t token, size_t index, size_t count) noexcept;
bool pectin_audio_report_enabled(Loan *, uint32_t token, bool enabled) noexcept;
bool pectin_audio_finish(Loan *, uint32_t token, bool enabled, bool expected, bool original) noexcept;
bool pectin_audio_finish_missing(Loan *, uint32_t token, bool independently_enabled) noexcept;
bool pectin_audio_retire_if_changed(Loan *, uint32_t current_token) noexcept;
}

// Hold the display lock across each operation. Only metadata crosses the
// boundary, so the compiler retains the extent of each native packet copy.
template<size_t N>
class RecordLoan {
    static_assert(N > 0);
    using Record = uint32_t[N];
    Loan loan_{};
    Record original_{}, expected_{};

    static bool equal(const Record &a, const Record &b) noexcept {
        for (size_t i = 0; i < N; ++i)
            if (a[i] != b[i]) return false;
        return true;
    }

public:
    bool pending() const noexcept { return pectin_audio_pending(loan_); }

    bool capture(uint32_t token, const Record &original, bool enabled) noexcept {
        if (!pectin_audio_capture(&loan_, token, enabled)) return false;
        for (size_t i = 0; i < N; ++i) original_[i] = expected_[i] = original[i];
        return true;
    }

    bool note_missing(uint32_t token) noexcept { return pectin_audio_note_missing(&loan_, token); }

    bool matches(uint32_t token, const Record &observed, bool enabled) const noexcept {
        return pectin_audio_matches(loan_, token, enabled, equal(observed, expected_));
    }

    bool original_enabled(uint32_t token) const noexcept { return pectin_audio_original_enabled(loan_, token); }

    bool saved(uint32_t token, Record &out) const noexcept {
        if (!pectin_audio_saved(loan_, token)) return false;
        for (size_t i = 0; i < N; ++i) out[i] = original_[i];
        return true;
    }

    bool report_word(uint32_t token, size_t index, uint32_t value) noexcept {
        if (!pectin_audio_report_word(loan_, token, index, N)) return false;
        expected_[index] = value;
        return true;
    }

    bool report_enabled(uint32_t token, bool value) noexcept {
        return pectin_audio_report_enabled(&loan_, token, value);
    }

    bool finish(uint32_t token, const Record &observed, bool enabled) noexcept {
        return pectin_audio_finish(&loan_, token, enabled, equal(observed, expected_), equal(observed, original_));
    }

    bool finish_missing(uint32_t token, bool independently_enabled) noexcept {
        return pectin_audio_finish_missing(&loan_, token, independently_enabled);
    }

    bool retire_if_changed(uint32_t current_token) noexcept {
        return pectin_audio_retire_if_changed(&loan_, current_token);
    }
};

} // namespace pectin::restoration
