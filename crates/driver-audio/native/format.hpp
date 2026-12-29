#pragma once

#include <stddef.h>
#include <stdint.h>

// hdmi_audio_format.hpp supplies the shared stream types and the seven
// compile-time rate records used by both the audio driver and its checks.
namespace pectin::hdmi_audio {

struct Subframe {
    uint32_t slot, word;
};

static_assert(sizeof(StreamFormat) == 8 && alignof(StreamFormat) == 4);
static_assert(offsetof(StreamFormat, channels) == 4 && offsetof(StreamFormat, bits) == 5);
static_assert(sizeof(StreamWords) == 24 && alignof(StreamWords) == 4);
static_assert(offsetof(StreamWords, config) == 4 && offsetof(StreamWords, mapping) == 8);
static_assert(offsetof(StreamWords, packet) == 12 && offsetof(StreamWords, recovery_n) == 16);
static_assert(offsetof(StreamWords, cts) == 20);
static_assert(sizeof(PcmRate) == 16 && alignof(PcmRate) == 4);
static_assert(offsetof(PcmRate, mai_divider) == 4 && offsetof(PcmRate, cta_bit) == 8);
static_assert(offsetof(PcmRate, mai_code) == 9 && offsetof(PcmRate, iec_code) == 10);
static_assert(offsetof(PcmRate, n) == 12 && sizeof(kPcmRates) == 112);
static_assert(sizeof(Subframe) == 8 && alignof(Subframe) == 4 && offsetof(Subframe, word) == 4);
static_assert(sizeof(DmaControlBlock) == 32 && alignof(DmaControlBlock) == 32);
static_assert(kBlockFrames == 192 && kRingFrames == 12288);

extern "C" {
const PcmRate *pectin_audio_supported_format(const PcmRate *, LpcmRates, StreamFormat) noexcept;
StreamFormat pectin_audio_default_format(const PcmRate *, LpcmRates) noexcept;
LpcmRates pectin_audio_fitting_rates(const PcmRate *, LpcmRates, uint32_t packets) noexcept;
uint32_t pectin_audio_packets_per_second(uint32_t tmds, uint32_t a, uint32_t b, uint32_t depth) noexcept;
bool pectin_audio_fits_link(uint32_t channels, uint32_t hz, uint32_t packets) noexcept;
StreamWords pectin_audio_stream_words(uint32_t tmds_hz, uint32_t sample_hz, uint32_t n, uint32_t channels) noexcept;
uint8_t pectin_audio_word_length(uint32_t bits) noexcept;
Subframe pectin_audio_subframe(int32_t sample, uint32_t frame, uint32_t channel, uint8_t rate, uint8_t length) noexcept;
bool pectin_audio_dma_block(uint64_t samples, uint64_t block, uint64_t fifo, uint32_t request,
                            uint32_t bytes, bool interrupt, uint32_t *words) noexcept;
uint32_t pectin_audio_dma_frame(uint32_t source, uint32_t info, uint64_t base, uint8_t channels) noexcept;
}

inline const PcmRate *supported_format(const LpcmRates &sink, const StreamFormat &format) noexcept {
    return pectin_audio_supported_format(kPcmRates, sink, format);
}

inline StreamFormat default_format(const LpcmRates &sink) noexcept {
    return pectin_audio_default_format(kPcmRates, sink);
}

inline uint32_t packets_per_second(uint32_t tmds, uint32_t a, uint32_t b, uint32_t depth) noexcept {
    return pectin_audio_packets_per_second(tmds, a, b, depth);
}

inline bool fits_link(uint32_t channels, uint32_t hz, uint32_t packets) noexcept {
    return pectin_audio_fits_link(channels, hz, packets);
}

inline LpcmRates fitting_rates(LpcmRates sink, uint32_t packets) noexcept {
    return pectin_audio_fitting_rates(kPcmRates, sink, packets);
}

inline uint8_t iec_word_length(uint32_t bits) noexcept { return pectin_audio_word_length(bits); }

inline bool dma_block(uint64_t samples, uint64_t block, uint64_t fifo, uint32_t dreq,
                      uint32_t bytes, DmaControlBlock &out, bool int_enable = false) noexcept {
    return pectin_audio_dma_block(samples, block, fifo, dreq, bytes, int_enable, out.words);
}

} // namespace pectin::hdmi_audio
