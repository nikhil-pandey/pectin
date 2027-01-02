#pragma once

#include "bcm2712_resources.hpp"
#include "hdmi_audio_bcm2712.hpp"
#include "hdmi_sink.hpp"
#include "hdmi_clock_bcm2712.hpp"

#include <stddef.h>
#include <stdint.h>

// See Project Malum: https://github.com/Cam396/ProjectMalum/commit/bf11e5c
// See Linux: https://github.com/raspberrypi/linux/blob/ba32401d1a428be5a16e4900d03ec8334f8e5a42/drivers/gpu/drm/vc4/vc4_hdmi.c
namespace pectin::hdmi_audio {

inline constexpr uint32_t kMaxChannels = 8;
inline constexpr uint32_t kBlockFrames = 192;
inline constexpr uint32_t kRingFrames = 64 * kBlockFrames;
inline constexpr uint32_t kMaxDmaBytes = kRingFrames * kMaxChannels * sizeof(uint32_t);

inline constexpr uint32_t kDescriptorBytes = 32;

} // namespace pectin::hdmi_audio

#include "../../crates/driver-audio/native/format.hpp"
