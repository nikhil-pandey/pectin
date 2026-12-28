#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::bootdev {

// Match the firmware nodes in fdt.rs.
enum NodeKind : uint8_t {
    kOther, kRoot, kChosen, kBootloader, kBootloaderUsb, kPower, kSoc, kHdmi0, kHdmi1, kAxi, kDma40, kEth,
    kPcie2, kRp1, kI2C1, kSpi0, kTarget
};

struct HdmiAudioNode {
    char compatible[20];
    uint32_t dma_parent, dma_request;
};

// Collected directly into the zeroed boot state. No pointers into the firmware copy.
struct Firmware {
    uint32_t boot_mode, partition, rsts, power_reset;
    uint32_t usb_version, usb_port, usb_route, usb_lun;
    HdmiAudioNode hdmi[2];
    uint32_t dma40_phandle, dma40_cells, dma40_channel_mask;
    uint8_t canonical[16], gpt[16]; // uuid_parse order and GPT on-disk order
    char text[37];                 // Uppercase UUID as published by IOGUIDPartitionScheme
    uint8_t eth_mac[6];
    bool have_boot_mode, have_partition, have_rsts, have_power_reset, have_usb;
    bool recorded, record_malformed, dma40_compatible, have_eth_mac;
};

static_assert(sizeof(HdmiAudioNode) == 28 && alignof(HdmiAudioNode) == 4);
static_assert(offsetof(HdmiAudioNode, compatible) == 0 && offsetof(HdmiAudioNode, dma_parent) == 20);
static_assert(offsetof(HdmiAudioNode, dma_request) == 24);
static_assert(sizeof(Firmware) == 184 && alignof(Firmware) == 4);
static_assert(offsetof(Firmware, boot_mode) == 0 && offsetof(Firmware, partition) == 4);
static_assert(offsetof(Firmware, rsts) == 8 && offsetof(Firmware, power_reset) == 12);
static_assert(offsetof(Firmware, usb_version) == 16 && offsetof(Firmware, usb_port) == 20);
static_assert(offsetof(Firmware, usb_route) == 24 && offsetof(Firmware, usb_lun) == 28);
static_assert(offsetof(Firmware, hdmi) == 32 && offsetof(Firmware, dma40_phandle) == 88);
static_assert(offsetof(Firmware, dma40_cells) == 92 && offsetof(Firmware, dma40_channel_mask) == 96);
static_assert(offsetof(Firmware, canonical) == 100 && offsetof(Firmware, gpt) == 116);
static_assert(offsetof(Firmware, text) == 132 && offsetof(Firmware, eth_mac) == 169);
static_assert(offsetof(Firmware, have_boot_mode) == 175 && offsetof(Firmware, have_partition) == 176);
static_assert(offsetof(Firmware, have_rsts) == 177 && offsetof(Firmware, have_power_reset) == 178);
static_assert(offsetof(Firmware, have_usb) == 179 && offsetof(Firmware, recorded) == 180);
static_assert(offsetof(Firmware, record_malformed) == 181 && offsetof(Firmware, dma40_compatible) == 182);
static_assert(offsetof(Firmware, have_eth_mac) == 183);

// A non-null key identifies a property. A null key closes a target on the
// indicated bus. Borrowed property bytes remain valid until the walk returns.
using Visit = void (*)(void *context, NodeKind node, const char *key, const uint8_t *data, uint32_t size) noexcept;
extern "C" {
// Only target properties and end events go back to the native header collector.
const char *pectin_storage_firmware(const uint8_t *bytes, uint32_t size, Firmware *out,
                                    int (*parse)(const char *, uint8_t *), void *context, Visit target) noexcept;
void pectin_storage_format_uuid(const uint8_t uuid[16], char text[37]) noexcept;
bool pectin_storage_root_entry(const uint8_t *entry, const uint8_t gpt[16]) noexcept;
bool pectin_storage_publish_sd(uint32_t mode, bool recorded, bool has_apfs, bool holds_root) noexcept;
}

} // namespace pectin::bootdev
