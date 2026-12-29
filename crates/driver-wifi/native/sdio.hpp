#pragma once

namespace pectin::sdio {

struct Transfer {
    uint32_t argument;
    uint32_t block_size;
    uint32_t blocks;
    uint16_t mode;
};

static_assert(sizeof(CisInfo) == 8 && alignof(CisInfo) == 2);
static_assert(offsetof(CisInfo, vendor) == 0 && offsetof(CisInfo, device) == 2);
static_assert(offsetof(CisInfo, block_size) == 4 && offsetof(CisInfo, has_identity) == 6);
static_assert(sizeof(Transfer) == 16 && alignof(Transfer) == 4);
static_assert(offsetof(Transfer, argument) == 0 && offsetof(Transfer, block_size) == 4);
static_assert(offsetof(Transfer, blocks) == 8 && offsetof(Transfer, mode) == 12);

// The caller lends one exclusive host until discovery returns. CMD52
// checks R5. Each CMD53 reads a single four-byte word into ordinary RAM.
struct Discovery {
    void *host;
    bool (*cmd52)(void *, uint32_t argument, uint32_t *response) noexcept;
    bool (*read_word)(void *, const Transfer *, uint8_t *bytes) noexcept;
};

static_assert(sizeof(Discovery) == 24 && alignof(Discovery) == 8);
static_assert(offsetof(Discovery, host) == 0 && offsetof(Discovery, cmd52) == 8);
static_assert(offsetof(Discovery, read_word) == 16);

extern "C" {
unsigned pectin_wifi_cmd5_functions(uint32_t) noexcept;
uint32_t pectin_wifi_cmd5_voltage(uint32_t) noexcept;
bool pectin_wifi_ddr50(uint8_t, uint8_t) noexcept;
uint32_t pectin_wifi_clock(uint32_t, uint32_t) noexcept;
bool pectin_wifi_direct(bool, unsigned, uint32_t, uint8_t, bool, uint32_t *) noexcept;
bool pectin_wifi_transfer(bool, unsigned, uint32_t, bool, bool, unsigned, size_t, bool, Transfer *) noexcept;
bool pectin_wifi_matches_cis(const CisInfo *, const CisInfo *, const CisInfo *) noexcept;
bool pectin_wifi_cis(const Discovery *, unsigned, uint32_t *address, CisInfo *) noexcept;
}

inline unsigned cmd5_function_count(uint32_t r4) noexcept {
    return pectin_wifi_cmd5_functions(r4);
}

inline uint32_t cmd5_wlan_voltage(uint32_t r4) noexcept {
    return pectin_wifi_cmd5_voltage(r4);
}

inline bool cccr_ddr50(uint8_t revision, uint8_t uhs_support) noexcept {
    return pectin_wifi_ddr50(revision, uhs_support);
}

inline bool direct_arg(Direction direction, unsigned function, uint32_t address, uint8_t value,
                       bool read_after_write, uint32_t &out) noexcept {
    return pectin_wifi_direct(direction == Direction::Write, function, address, value, read_after_write, &out);
}

inline bool cyw43455_cis_matches(const CisInfo &common, const CisInfo &function1, const CisInfo &function2) noexcept {
    return pectin_wifi_matches_cis(&common, &function1, &function2);
}

} // namespace pectin::sdio
