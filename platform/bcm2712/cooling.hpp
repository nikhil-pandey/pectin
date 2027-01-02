#pragma once
#include "firmware_tree.hpp"

namespace pectin::fan {

enum class Route : uint8_t { Unknown, Disabled, Other, Connector };

struct Step {
    uint32_t enter, hysteresis, level;
};
struct Config {
    Route route;
    bool tach, valid;
    Step steps[4];
    uint32_t period_ns, poll_ms, critical;
};

} // namespace pectin::fan

#include "../../crates/driver-sensors/native/cooling_policy.hpp"
