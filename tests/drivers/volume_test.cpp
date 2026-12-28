// SPDX-License-Identifier: MIT
#ifdef PECTIN_CPP_REFERENCE
#include "volume.hpp"
#else
#include "../../crates/driver-audio/native/volume.hpp"
#endif

#include <cassert>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>

using namespace pectin;

namespace {
int32_t convert(float value, uint32_t gain, unsigned bits) {
    uint32_t word;
    std::memcpy(&word, &value, sizeof word);
    return volume::to_pcm(word, gain, bits);
}

int32_t expected(float value, uint32_t gain, unsigned bits) {
    const double full = std::ldexp(1.0, static_cast<int>(bits) - 1);
    const double sample = std::round(static_cast<double>(value) * gain / 65536.0 * full);
    return static_cast<int32_t>(std::fmin(std::fmax(sample, -full), full - 1));
}
}

int main() {
    static_assert(volume::kMinDecibels == -(63 << 16) - (1 << 15));
    assert(volume::gain(0) == 0 && volume::gain(volume::kMaxLevel) == volume::kUnity);
    for (int32_t level = 1; level <= volume::kMaxLevel; ++level) {
        const double exact = 65536.0 * std::pow(10.0, (level - volume::kMaxLevel) / 40.0);
        assert(std::fabs(volume::gain(level) - exact) <= 0.51);
        assert(volume::gain(level) > volume::gain(level - 1));
    }

    uint32_t gain = volume::kUnity, steps = 0;
    for (; gain != 0; ++steps) gain = volume::approach(gain, 0);
    assert(steps == 256);
    for (; gain != 1000; --steps) gain = volume::approach(gain, 1000);
    assert(steps == 252 && volume::approach(1000, 1000) == 1000);

    for (unsigned bits : {16u, 20u, 24u}) {
        const int32_t full = 1 << (bits - 1);
        // Samples that fit the output pass unchanged at full volume.
        for (int32_t sample = -full; sample < full; sample += bits == 16 ? 1 : 7)
            assert(convert(static_cast<float>(sample) / static_cast<float>(full), volume::kUnity, bits) == sample);
        uint32_t random = 1;
        for (unsigned i = 0; i < 2'000'000; ++i) {
            random = random * 1664525 + 1013904223;
            const float value = std::ldexp(static_cast<float>(static_cast<int32_t>(random)), -30 - static_cast<int>(i % 28));
            for (int32_t level : {0, 1, 60, 126, 127})
                assert(convert(value, volume::gain(level), bits) == expected(value, volume::gain(level), bits));
        }
        for (uint32_t level : {volume::kUnity, volume::gain(1)}) {
            assert(convert(INFINITY, level, bits) == full - 1 && convert(-INFINITY, level, bits) == -full);
            assert(convert(1e30f, level, bits) == full - 1 && convert(1e-30f, level, bits) == 0);
            assert(convert(NAN, level, bits) == 0 && convert(-0.0f, level, bits) == 0);
        }
        assert(convert(INFINITY, 0, bits) == 0);
    }
    std::puts("PASS volume steps, ramp and rounding at 16, 20 and 24 bits");
}
