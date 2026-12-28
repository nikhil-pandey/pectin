#pragma once
#include <stdint.h>

namespace pectin::bootdev {

// Match the firmware nodes and token results in fdt.rs and boot.rs.
enum NodeKind : uint8_t {
    kOther, kRoot, kChosen, kBootloader, kBootloaderUsb, kPower, kSoc, kHdmi0, kHdmi1, kAxi, kDma40, kEth,
    kPcie2, kRp1, kI2C1, kSpi0, kTarget
};
enum class Selection : uint8_t { Absent, Malformed, Recorded };

// A non-null key identifies a property. A null key closes a target on the
// indicated bus. Borrowed property bytes remain valid until the walk returns.
using Visit = void (*)(void *context, NodeKind node, const char *key, const uint8_t *data, uint32_t size) noexcept;
extern "C" {
const char *pectin_storage_walk_fdt(const uint8_t *bytes, uint32_t size, void *context, Visit visit) noexcept;
Selection pectin_storage_bootargs(const uint8_t *bytes, uint32_t size, uint8_t canonical[16], uint8_t gpt[16],
                                  char text[37], int (*parse)(const char *, uint8_t *)) noexcept;
void pectin_storage_format_uuid(const uint8_t uuid[16], char text[37]) noexcept;
bool pectin_storage_root_entry(const uint8_t *entry, const uint8_t gpt[16]) noexcept;
bool pectin_storage_publish_sd(uint32_t mode, bool recorded, bool has_apfs, bool holds_root) noexcept;
}

} // namespace pectin::bootdev
