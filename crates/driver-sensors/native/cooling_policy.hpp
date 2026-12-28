#pragma once
#include "../../platform-firmware/native/tree.hpp"

namespace pectin::fan {

static_assert(sizeof(Config) == 64 && alignof(Config) == 4 && sizeof(Step) == 12);
static_assert(offsetof(Config, steps) == 4 && offsetof(Config, critical) == 60);
static_assert(unsigned(Route::Unknown) == 0 && unsigned(Route::Disabled) == 1 &&
              unsigned(Route::Other) == 2 && unsigned(Route::Connector) == 3);

extern "C" void pectin_fan_discover(firmware::TreeView, Config *) noexcept;

inline Config discover(firmware::Tree tree) noexcept {
    Config config{};
    pectin_fan_discover(firmware::view(tree), &config);
    return config;
}

} // namespace pectin::fan
