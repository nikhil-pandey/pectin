#pragma once
#include <stdint.h>
#include <stddef.h>

namespace pectin::smc {

enum class Action : uint32_t {
    Done = 0, ReadSoc = 2, ReadNvme = 3,
};

struct Decision {
    Action action;
    uint32_t value;
};

static_assert(sizeof(Decision) == 8 && alignof(Decision) == 4 && offsetof(Decision, value) == 4);
struct Command {
    Action action;
    int32_t status;
};
struct Keys {
    uint32_t count;
    bool active;
};
static_assert(sizeof(Command) == 8 && offsetof(Command, status) == 4);
static_assert(sizeof(Keys) == 8 && offsetof(Keys, active) == 4);

extern "C" {
void pectin_fan_release(uintptr_t client) noexcept;
Keys pectin_smc_key_count(bool (*online)() noexcept) noexcept;
// Done returns the event level in value, or zero to suppress the event.
// ReadSoc and ReadNvme request a live driver call after Rust returns.
Decision pectin_smc_hid_temperature(uint32_t id) noexcept;
}

} // namespace pectin::smc
