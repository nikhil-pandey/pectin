#pragma once

#include "bcm2712_resources.hpp"
#include "hdmi_audio_bcm2712.hpp"
#include "hdmi_sink.hpp"
#include "hdmi_clock_bcm2712.hpp"

#include <stddef.h>
#include <stdint.h>

// Native packet layout from audio_image.hpp (MIT).
namespace audio_image {
struct Image {
    uint32_t words[9];
};
} // namespace audio_image

// See Project Malum: https://github.com/Cam396/ProjectMalum/commit/bf11e5c
// See Linux: https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c
namespace pectin::hdmi_audio {

inline constexpr uint32_t kMaxChannels = 8;
inline constexpr uint32_t kBlockFrames = 192;
inline constexpr uint32_t kRingFrames = 64 * kBlockFrames;
inline constexpr uint32_t kMaxDmaBytes = kRingFrames * kMaxChannels * sizeof(uint32_t);

constexpr uint32_t dma_bytes(uint32_t channels) noexcept {
    return kRingFrames * channels * static_cast<uint32_t>(sizeof(uint32_t));
}

struct StreamWords {
    uint32_t run, config, mapping, packet, recovery_n, cts;
};

using AudioInfoFrame = audio_image::Image;

struct alignas(32) DmaControlBlock {
    uint32_t words[8];
};

} // namespace pectin::hdmi_audio

#include "../../crates/driver-audio/native/format.hpp"
