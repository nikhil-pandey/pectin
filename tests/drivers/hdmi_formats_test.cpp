// SPDX-License-Identifier: MIT
#include "hdmi_audio_format.hpp"
#include <cassert>
#include <cstdio>
#include <initializer_list>
#include <vector>

using namespace pectin::hdmi_audio;
#ifdef PECTIN_CPP_REFERENCE
using pectin::hdmi_packets::has_speakers;
#endif
using pectin::hdmi_packets::lpcm_rates;

namespace {
using Block = std::vector<uint8_t>;

// A base block and one CTA-861 extension with these data blocks.
LpcmRates parse(std::initializer_list<Block> blocks, bool basic_audio = true) {
    uint8_t edid[256] = {0, 255, 255, 255, 255, 255, 255, 0};
    edid[126] = 1;
    auto *extension = edid + 128;
    extension[0] = 2;
    extension[1] = 3;
    extension[3] = basic_audio ? 0x40 : 0;
    size_t at = 4;
    for (const auto &block : blocks)
        for (auto byte : block) extension[at++] = byte;
    extension[2] = static_cast<uint8_t>(at);
    for (auto *start : {edid, extension}) {
        uint8_t sum = 0;
        for (unsigned i = 0; i < 127; ++i) sum = static_cast<uint8_t>(sum + start[i]);
        start[127] = static_cast<uint8_t>(0 - sum);
    }
    return lpcm_rates(edid, sizeof edid);
}

const Block kSurround{0x23, 0x0f, 0x7f, 0x07}; // LPCM, 8 channels, 32 to 192 kHz, 16 to 24 bits
constexpr LpcmRates kStereo{{{0x7f, 0x7f, 0x7f}}};

void check_edid() {
    assert(parse({}, false) == LpcmRates{});
    assert(parse({}) == (LpcmRates{{{7, 0, 0}}}));
    // Sample sizes keep their own rates, also across descriptors.
    assert(parse({{0x26, 0x09, 0x07, 0x07, 0x09, 0x18, 0x01}}) == (LpcmRates{{{0x1f, 7, 7}}}));
    // Another codec offers no PCM.
    assert(parse({{0x23, 0x15, 0x7f, 0x07}}) == (LpcmRates{{{7, 0, 0}}}));

    // Surround needs the speakers as well.
    assert(parse({kSurround}) == kStereo);
    assert(parse({kSurround, {0x83, 0x01, 0, 0}}) == kStereo);
    const LpcmRates six{{{0x7f, 0x7f, 0x7f}, {0x7f, 0x7f, 0x7f}}};
    const LpcmRates eight{{{0x7f, 0x7f, 0x7f}, {0x7f, 0x7f, 0x7f}, {0x7f, 0x7f, 0x7f}}};
    assert(parse({kSurround, {0x83, 0x0f, 0, 0}}) == six);
    assert(parse({kSurround, {0x83, 0x4f, 0, 0}}) == eight);
    assert(parse({kSurround, {0x83, 0x0f, 0x08, 0}}) == eight);
    assert(parse({{0x83, 0x4f, 0, 0}, kSurround}) == eight);
    // Six channels do not make eight, even with the speakers.
    assert(parse({{0x23, 0x0d, 0x04, 0x01}, {0x83, 0x4f, 0, 0}}) == (LpcmRates{{{7, 0, 0}, {4, 0, 0}}}));
#ifdef PECTIN_CPP_REFERENCE
    assert(!has_speakers(0x4b, 6) && has_speakers(0, 2)); // No center
#else
    // The EDID without a speaker block above covers stereo. A missing center rules out 5.1.
    assert(parse({kSurround, {0x83, 0x4b, 0, 0}}) == kStereo);
#endif
    std::puts("PASS sample sizes, channels and speakers from the EDID");
}

constexpr uint32_t horizontal_a(uint32_t active, uint32_t front) { return front << 16 | active; }
constexpr uint32_t horizontal_b(uint32_t sync, uint32_t back) { return back << 16 | sync; }

void check_room() {
    // 1080p at 60 Hz: 6 packets for each of 67,500 lines.
    const uint32_t full_hd = packets_per_second(148500000, horizontal_a(1920, 88), horizontal_b(44, 148), 0);
    assert(full_hd == 405000 && fits_link(8, 192000, full_hd));
    // 10 bits per color stretch the blanking and the clock, but not the line.
    assert(packets_per_second(185625000, horizontal_a(1920, 88), horizontal_b(44, 148), 5) == 540000);
    // 480p at 60 Hz has room for 48 kHz only.
    const uint32_t sd = packets_per_second(27000000, horizontal_a(720, 16), horizontal_b(62, 60), 4);
    assert(sd == 62936 && fits_link(8, 48000, sd) && !fits_link(6, 88200, sd) && fits_link(2, 192000, sd));
    // No room at all, and registers without a mode.
    assert(packets_per_second(148500000, horizontal_a(1920, 8), horizontal_b(32, 40), 0) == 0);
    assert(packets_per_second(148500000, 0, 0, 0) == 0);

    const LpcmRates sink{{{0x7f, 0, 0x7f}, {0x7f, 0, 0x7f}, {0x04, 0, 0}}};
    assert(fitting_rates(sink, full_hd) == sink);
    assert(fitting_rates(sink, sd) == (LpcmRates{{{0x7f, 0, 0x7f}, {7, 0, 7}, {4, 0, 0}}}));
    std::puts("PASS room for surround in the horizontal blanking");
}

void check_default() {
    assert(default_format(kStereo) == (StreamFormat{48000, 2, 24}));
    assert(default_format({{{7, 0, 0}}}) == (StreamFormat{48000, 2, 16}));
    assert(default_format({{{7, 0, 0x10}, {4, 4, 4}}}) == (StreamFormat{48000, 2, 16}));
    assert(default_format({{{2, 0, 0}}}) == (StreamFormat{44100, 2, 16}));
    assert(!supported_format(kStereo, {0, 2, 16}) && !supported_format(kStereo, default_format({})));
    std::puts("PASS stereo at 48 kHz by default");
}
}

int main() {
    check_edid();
    check_room();
    check_default();
}
