// SPDX-License-Identifier: MIT
#pragma once

// Include after the platform IOLock declarations. Both driver archives use
// the same published lock, including the first concurrent callers.
#include <stddef.h>

namespace pectin::hdmi_access {

struct Mutex {
    IOLock **slot;
    decltype(&kpi_IOLockAlloc) allocate;
    decltype(&kpi_IOLockFree) discard;
    decltype(&kpi_IOLockLock) enter;
    decltype(&kpi_IOLockUnlock) leave;
};

static_assert(__atomic_always_lock_free(sizeof(IOLock *), nullptr));
static_assert(sizeof(Mutex) == 40 && alignof(Mutex) == 8);
static_assert(offsetof(Mutex, slot) == 0 && offsetof(Mutex, allocate) == 8);
static_assert(offsetof(Mutex, discard) == 16 && offsetof(Mutex, enter) == 24);
static_assert(offsetof(Mutex, leave) == 32);

inline constinit IOLock *shared = nullptr;
inline constexpr Mutex mutex{&shared, kpi_IOLockAlloc, kpi_IOLockFree, kpi_IOLockLock, kpi_IOLockUnlock};

extern "C" IOLock *pectin_iokit_lifetime_handle(const Mutex *) noexcept;

class [[nodiscard]] Guard {
    IOLock *const acquired_;
public:
    Guard() noexcept : acquired_(pectin_iokit_lifetime_handle(&mutex)) {
        if (acquired_) kpi_IOLockLock(acquired_);
    }
    ~Guard() noexcept {
        if (acquired_) kpi_IOLockUnlock(acquired_);
    }
    explicit operator bool() const noexcept { return acquired_ != nullptr; }

    Guard(const Guard &) = delete;
    Guard &operator=(const Guard &) = delete;
    Guard(Guard &&) = delete;
    Guard &operator=(Guard &&) = delete;
};

} // namespace pectin::hdmi_access
