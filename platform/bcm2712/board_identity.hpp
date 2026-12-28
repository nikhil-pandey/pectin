#pragma once

#include <stdint.h>

namespace pectin::sysinfo {

static inline void append_cstr(char *dst, uint32_t cap, uint32_t &pos, const char *s) noexcept {
    while (*s && pos + 1u < cap) dst[pos++] = *s++;
    dst[pos] = '\0';
}

static inline void append_u32(char *dst, uint32_t cap, uint32_t &pos, uint32_t v) noexcept {
    char tmp[12];
    uint32_t n = 0u;
    do {
        tmp[n++] = static_cast<char>('0' + (v % 10u));
        v /= 10u;
    } while (v && n < sizeof(tmp));
    while (n > 0u && pos + 1u < cap) dst[pos++] = tmp[--n];
    dst[pos] = '\0';
}

// Both keyboard models share type 0x19. The factory memory field
// (bits 22:20) distinguishes the 16 GB 500+ from the 8 GB 500.
static inline bool is_500_plus(uint32_t rev) noexcept {
    return ((rev >> 4) & 0xFFu) == 0x19u && ((rev >> 20) & 7u) == 6u;
}

// About This Mac displays the model and the parenthesized revision separately.
static inline bool format_product_name(uint32_t rev, char *out, uint32_t cap) noexcept {
    if ((rev & (1u << 23)) == 0u || cap < 32u) return false;
    const uint32_t type = (rev >> 4) & 0xFFu;
    const uint32_t pcb_rev = rev & 0xFu;
    uint32_t pos = 0u;
    out[0] = '\0';

    switch (type) {
        case 0x17u:
            append_cstr(out, cap, pos, "Raspberry Pi 5 (Model B, Rev 1.");
            break;
        case 0x18u:
            append_cstr(out, cap, pos, "Raspberry Pi CM5 (eMMC, Rev 1.");
            break;
        case 0x19u:
            append_cstr(out, cap, pos, is_500_plus(rev) ? "Raspberry Pi 500+ (Rev 1."
                                                        : "Raspberry Pi 500 (Rev 1.");
            break;
        case 0x1au:
            append_cstr(out, cap, pos, "Raspberry Pi CM5 (Lite, Rev 1.");
            break;
        default: {
            static constexpr char kHex[] = "0123456789abcdef";
            append_cstr(out, cap, pos, "Raspberry Pi (Board 0x");
            if (pos + 2u < cap) {
                out[pos++] = kHex[(type >> 4) & 0xFu];
                out[pos++] = kHex[type & 0xFu];
                out[pos] = '\0';
            }
            append_cstr(out, cap, pos, ", Rev 1.");
            break;
        }
    }
    append_u32(out, cap, pos, pcb_rev);
    append_cstr(out, cap, pos, ")");
    return pos > 0u;
}

static inline const char *decode_soc_name(uint32_t rev) noexcept {
    if ((rev & (1u << 23)) == 0u) return nullptr;
    switch ((rev >> 12) & 0xFu) {
        case 0u: return "Broadcom BCM2835";
        case 1u: return "Broadcom BCM2836";
        case 2u: return "Broadcom BCM2837";
        case 3u: return "Broadcom BCM2711";
        case 4u: return "Broadcom BCM2712";
        default: return nullptr;
    }
}

// Broadcom and Apple number steppings alike: 0x21 is C1 and 0x30 is D0.
static inline bool decode_chip_revision(uint32_t product_id, uint32_t &revision) noexcept {
    if ((product_id >> 16) != 0x2712u) return false;
    revision = product_id & 0xFFu;
    return true;
}

// macOS picks the picture in About This Mac by model and color. The board type stands in for the color
// (PectinTypes.bundle). Bit 8 marks the 500+. MobileGestalt reads the last of four words.
static inline bool format_housing_color(uint32_t rev, uint32_t (&out)[4]) noexcept {
    if ((rev & (1u << 23)) == 0u) return false;
    out[0] = out[1] = out[2] = 0u;
    out[3] = (rev >> 4) & 0xFFu;
    if (is_500_plus(rev)) out[3] |= 0x100u;
    return true;
}

}  // namespace pectin::sysinfo
