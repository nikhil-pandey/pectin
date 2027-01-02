#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pectin::mbox::property { struct Channel; }

namespace pectin::sysinfo {

struct Register {
    const char *vendor;
    uint32_t value, density_gb, width;
    bool valid, malformed;
};
static_assert(sizeof(Register) == 24 && alignof(Register) == 8);
static_assert(offsetof(Register, vendor) == 0 && offsetof(Register, value) == 8);
static_assert(offsetof(Register, density_gb) == 12 && offsetof(Register, width) == 16);
static_assert(offsetof(Register, valid) == 20 && offsetof(Register, malformed) == 21);

extern "C" {
Register pectin_board_register(const mbox::property::Channel *, uint8_t number, char reply[160]) noexcept;
bool pectin_board_version(const mbox::property::Channel *, bool bootloader, char output[128]) noexcept;
uint32_t pectin_board_config(const mbox::property::Channel *, char output[1024]) noexcept;
// Provide an initialized name buffer of cap bytes and a separate SoC output.
bool pectin_board_product(uint32_t rev, char *out, uint32_t cap, const char **soc) noexcept;
bool pectin_board_decode_chip_revision(uint32_t product_id, uint32_t *revision) noexcept;
bool pectin_board_format_housing_color(uint32_t rev, uint32_t *out) noexcept;
}

}  // namespace pectin::sysinfo
