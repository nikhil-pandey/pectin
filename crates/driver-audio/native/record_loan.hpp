// SPDX-License-Identifier: MIT
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::hdmi_audio {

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

struct Slot {
    Loan loan;
    bool quiesced, enable_only, armed;
};

static_assert(sizeof(Slot) == 84 && alignof(Slot) == 4);
static_assert(offsetof(Slot, loan) == 0 && offsetof(Slot, quiesced) == 80);
static_assert(offsetof(Slot, enable_only) == 81 && offsetof(Slot, armed) == 82);

struct Session {
    Slot slot;
    bool owned, ungated, dma_stuck;
};

enum class Acquire : uint32_t { ready = 0, link_changed = 1, cancelled = 2 };
enum class Stop : uint32_t { complete = 0, failed = 1, pinned = 2, pending = 3 };
static_assert(sizeof(Acquire) == 4 && sizeof(Stop) == 4);
static_assert(sizeof(Session) == 88 && alignof(Session) == 4);
static_assert(offsetof(Session, slot) == 0 && offsetof(Session, owned) == 84);
static_assert(offsetof(Session, ungated) == 85 && offsetof(Session, dma_stuck) == 86);

struct LinkIo;
struct Running;

extern "C" {
bool pectin_audio_begin(const LinkIo *, Running, Session *) noexcept;
Acquire pectin_audio_acquire(const LinkIo *, Running, Session *) noexcept;
Stop pectin_audio_stop(const LinkIo *, Running, Session *, uint32_t config, bool transport) noexcept;
}

} // namespace pectin::hdmi_audio
