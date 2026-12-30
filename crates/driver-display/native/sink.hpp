// SPDX-License-Identifier: MIT
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin {
namespace display_link {

struct SinkState {
    bool pending, clear, completed;
};
enum class Action : uint8_t { done = 0, prepare = 1, live = 2, retire = 3, detach = 4 };
struct Step {
    Action phase;
    uint8_t writes, delay_ms, offset, value;
    bool success;
};
static_assert(sizeof(SinkState) == 3 && alignof(SinkState) == 1);
static_assert(offsetof(SinkState, clear) == 1 && offsetof(SinkState, completed) == 2);
static_assert(sizeof(Step) == 6 && alignof(Step) == 1);
static_assert(offsetof(Step, writes) == 1 && offsetof(Step, delay_ms) == 2);
static_assert(offsetof(Step, offset) == 3 && offsetof(Step, value) == 4 && offsetof(Step, success) == 5);

} // namespace display_link

extern "C" display_link::Step pectin_display_sink(display_link::SinkState*, display_link::Action,
                                                   uint64_t hz, bool high_supported,
                                                   uint8_t writes, bool acknowledged);

struct SinkPhase {
    uint32_t writes;
    bool success;
};

class SinkHandshake {
    using Action = display_link::Action;

public:
    constexpr explicit SinkHandshake(uint32_t port) noexcept : port_(port) {}

    void detach() noexcept {
        (void)pectin_display_sink(&state_, Action::detach, 0, false, 0, false);
    }

    [[nodiscard]] SinkPhase prepare(uint64_t rate, bool high_supported,
                                    auto&& write, auto&& pause) noexcept {
        return run(Action::prepare, rate, high_supported, write, pause);
    }

    [[nodiscard]] SinkPhase live(auto&& write, auto&& pause) noexcept {
        return run(Action::live, 0, false, write, pause);
    }

    [[nodiscard]] SinkPhase retire(auto&& write, auto&& pause) noexcept {
        return run(Action::retire, 0, false, write, pause);
    }

private:
    const uint32_t port_;
    display_link::SinkState state_{};

    // Keep the HDMI lock across the sequence. Each attempt maps its own DDC
    // controller and calls the transport only after Rust releases the port.
    SinkPhase run(Action phase, uint64_t rate, bool high_supported, auto& write, auto& pause) noexcept {
        auto step = pectin_display_sink(&state_, phase, rate, high_supported, 0, false);
        while (step.phase != Action::done) {
            if (step.delay_ms) pause(step.delay_ms);
            const bool acknowledged = write(port_, step.offset, step.value);
            step = pectin_display_sink(&state_, step.phase, rate, high_supported, step.writes, acknowledged);
        }
        return {step.writes, step.success};
    }
};

} // namespace pectin
