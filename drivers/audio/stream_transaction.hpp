// SPDX-License-Identifier: MIT
#pragma once

namespace pectin::audio::stream_transaction {

// Enter with the lock held, the packet saved, ownership marked and silence primed.
// link_matches checks both connection and clock. poll_active must bound its wait
// and require an active channel without errors. Cleanup owns all rollback.
[[nodiscard]] constexpr bool start(auto& hooks) noexcept {
    if (hooks.current() && hooks.link_matches() &&
        hooks.current() && hooks.program() &&
        hooks.current() && hooks.verify_packet() &&
        hooks.current() && hooks.link_matches() &&
        hooks.current() && hooks.publish() &&
        hooks.current() && hooks.enable() &&
        hooks.current() && hooks.poll_active() && hooks.current()) {
        hooks.report();
        if (hooks.current()) return true;
    }
    hooks.cleanup();
    return false;
}

} // namespace pectin::audio::stream_transaction
