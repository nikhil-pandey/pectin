// SPDX-License-Identifier: MIT
#pragma once

#include "../../crates/driver-display/native/link_policy.hpp"
#include "word_wait.hpp"

namespace pectin::operations {

// Keep the validated frame and encoded image unchanged until the transfer completes.
struct TrustedImage {
    const uint32_t (&words)[9];
    explicit constexpr TrustedImage(const avi_image::Image& image) noexcept : words(image.words) {}
    TrustedImage(const avi_image::Image&&) = delete;
};

enum class Phase { invalid, inactive, active, complete };

struct Transfer {
    Phase phase;
    Status status;
    bounded_sample::result inactive, active;
};

constexpr bool fits_slot(uint64_t extent, uint64_t offset, uint64_t capacity) noexcept {
    return fits(extent, offset) && capacity >= 36 &&
           capacity <= extent - offset && offset <= UINT32_MAX - 32;
}

namespace detail {

constexpr bounded_sample::result evidence(Sample last) noexcept {
    return {last.sample, last.count, last.status == Status::matched};
}

} // namespace detail

// Use separate control and packet banks with matching active-high enable and status bits.
struct PacketLayout {
    uint64_t control_bytes, packet_bytes, config, status, byte_offset, slot_bytes;
    uint32_t mask;
};

template<PacketLayout L, class Region, class Keep = Continue>
[[nodiscard, gnu::always_inline]] constexpr Transfer upload(
    const Region& control, const Region& packet, const TrustedImage& input,
    Wait before, Wait after, auto&& sleep, Keep&& keep = {}) noexcept {
    static_assert(fits(L.control_bytes, L.config) && fits(L.control_bytes, L.status) &&
                  fits_slot(L.packet_bytes, L.byte_offset, L.slot_bytes) && L.mask);
    if (!before.attempts || !after.attempts || !valid(before) || !valid(after) ||
        &control == &packet || !control.valid() || !packet.valid()) return {};

    if (!replace_word(control, L.config, L.mask, 0)) return {};
    const auto idle = observe_word(control, L.status, L.mask, 0, before, sleep, keep);
    const auto inactive = detail::evidence(idle);
    if (!inactive.matched) return {Phase::inactive, idle.status, inactive, {}};
    for (uint32_t i = 0; i < 9; ++i)
        packet.wr32(static_cast<uint32_t>(L.byte_offset) + 4*i, input.words[i]);
    if (!replace_word(control, L.config, L.mask, L.mask))
        return {Phase::active, Status::invalid, inactive, {}};
    const auto last = observe_word(control, L.status, L.mask, L.mask, after, sleep, keep);
    const auto active = detail::evidence(last);
    return {active.matched ? Phase::complete : Phase::active, last.status, inactive, active};
}

} // namespace pectin::operations
