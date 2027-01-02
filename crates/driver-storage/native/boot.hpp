#pragma once
#include <stddef.h>
#include <stdint.h>

namespace pectin::header { struct Target; }
namespace pectin::bootdev {

struct FirmwareMapping {
    uint64_t base, length;
    uint32_t offset, bytes, words;
};
static_assert(sizeof(FirmwareMapping) == 32 && alignof(FirmwareMapping) == 8);
static_assert(offsetof(FirmwareMapping, base) == 0 && offsetof(FirmwareMapping, length) == 8);
static_assert(offsetof(FirmwareMapping, offset) == 16 && offsetof(FirmwareMapping, bytes) == 20);
static_assert(offsetof(FirmwareMapping, words) == 24);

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

// Lend an empty list. Each successful allocation supplies fresh storage for
// one target. The caller owns the resulting list even if the walk fails.
using AllocateTarget = header::Target *(*)() noexcept;
extern "C" {
const char *pectin_storage_mapping(const uint8_t range[16], uint32_t page_size, FirmwareMapping *out) noexcept;
const char *pectin_storage_mode_name(uint32_t mode) noexcept;
const char *pectin_storage_root_matching(const char text[37], bool existing, bool boot_uuid,
                                         char xml[256], uint32_t *length) noexcept;
const HdmiAudioNode *pectin_storage_audio_route(const Firmware *, uint32_t port, uint32_t channel) noexcept;
const char *pectin_storage_firmware(const uint8_t *bytes, uint32_t size, Firmware *out,
                                    int (*parse)(const char *, uint8_t *), header::Target **targets,
                                    AllocateTarget allocate) noexcept;
void pectin_storage_format_uuid(const uint8_t uuid[16], char text[37]) noexcept;
bool pectin_storage_publish_sd(uint32_t mode, bool recorded, bool has_apfs, bool holds_root) noexcept;
}

} // namespace pectin::bootdev
