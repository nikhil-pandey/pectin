// SPDX-License-Identifier: MIT
#pragma once

#include <stdint.h>

namespace pectin::volume {

// IOAudioFamily controls in half-decibel steps and Q16 gain.
inline constexpr int32_t kMaxLevel = 127;
inline constexpr int32_t kMinDecibels = -(kMaxLevel << 16) / 2;
inline constexpr uint32_t kUnity = 1u << 16;

extern "C" {
uint32_t pectin_audio_gain(int32_t level) noexcept;
uint32_t pectin_audio_approach(uint32_t from, uint32_t to) noexcept;
int32_t pectin_audio_to_pcm(uint32_t word, uint32_t gain, unsigned bits) noexcept;
}

inline uint32_t gain(int32_t level) noexcept { return pectin_audio_gain(level); }
inline uint32_t approach(uint32_t from, uint32_t to) noexcept { return pectin_audio_approach(from, to); }
inline int32_t to_pcm(uint32_t word, uint32_t gain, unsigned bits) noexcept {
    return pectin_audio_to_pcm(word, gain, bits);
}

} // namespace pectin::volume
