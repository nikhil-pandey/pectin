#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::sdhci {

struct Cid {
    uint32_t serial;
    uint16_t application;
    uint8_t manufacturer;
    char name[6], revision[4], date[8];
};

static_assert(sizeof(Cid) == 28 && alignof(Cid) == 4);
static_assert(offsetof(Cid, serial) == 0 && offsetof(Cid, application) == 4);
static_assert(offsetof(Cid, manufacturer) == 6 && offsetof(Cid, name) == 7);
static_assert(offsetof(Cid, revision) == 13 && offsetof(Cid, date) == 17);

extern "C" void pectin_sdhci_cid(Cid *, uint32_t, uint32_t, uint32_t, uint32_t) noexcept;
extern "C" const char *pectin_sdhci_spec_version(uint8_t, uint8_t, uint8_t) noexcept;
extern "C" const char *pectin_sdhci_card_type(uint64_t, bool) noexcept;
extern "C" void pectin_sdhci_serial(char *, uint32_t) noexcept;
extern "C" void pectin_sdhci_transport(char *, const char *, unsigned, uint32_t, bool) noexcept;

inline Cid decode_cid(const uint32_t words[4]) noexcept {
    Cid decoded{};
    pectin_sdhci_cid(&decoded, words[0], words[1], words[2], words[3]);
    return decoded;
}

inline const char *decode_sd_spec_version(const uint8_t scr[8]) noexcept {
    return pectin_sdhci_spec_version(scr[0], scr[2], scr[3]);
}

inline void format_transport(char (&out)[48], const char *mode, uint32_t mhz, bool adma) noexcept {
    if (!mode || !mhz) return;
    unsigned length = 0;
    while (length < sizeof(out) - 1 && mode[length]) ++length;
    pectin_sdhci_transport(out, mode, length, mhz, adma);
}

} // namespace pectin::sdhci
