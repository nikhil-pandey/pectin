#pragma once

#include <stdint.h>

namespace pectin::sysinfo {

extern "C" {
bool pectin_board_read_mr(const char *reply, uint32_t len, uint32_t *out) noexcept;
bool pectin_board_version_line(const char *reply, uint32_t len, uint32_t lines, char *out, uint32_t cap) noexcept;
bool pectin_board_format_product_name(uint32_t rev, char *out, uint32_t cap) noexcept;
const char *pectin_board_decode_soc_name(uint32_t rev) noexcept;
bool pectin_board_decode_chip_revision(uint32_t product_id, uint32_t *revision) noexcept;
bool pectin_board_format_housing_color(uint32_t rev, uint32_t *out) noexcept;
}

// gencmd initializes only the bytes through the first NUL in the response.
template <uint32_t N>
inline uint32_t reply_length(const char (&reply)[N]) noexcept {
    uint32_t n = 0;
    while (n < N && reply[n]) ++n;
    return n;
}

inline bool format_product_name(uint32_t rev, char *out, uint32_t cap) noexcept {
    return pectin_board_format_product_name(rev, out, cap);
}

inline const char *decode_soc_name(uint32_t rev) noexcept {
    return pectin_board_decode_soc_name(rev);
}

inline bool decode_chip_revision(uint32_t product_id, uint32_t &revision) noexcept {
    return pectin_board_decode_chip_revision(product_id, &revision);
}

inline bool format_housing_color(uint32_t rev, uint32_t (&out)[4]) noexcept {
    return pectin_board_format_housing_color(rev, out);
}

}  // namespace pectin::sysinfo
