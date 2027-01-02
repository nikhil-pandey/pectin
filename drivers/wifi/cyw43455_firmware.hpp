#pragma once

#include "sdio_bcm2712.hpp"
#include "firmware.hpp"

namespace pectin::wifi {

// The Rust card carries the window and discovered cores. Reconstruction
// after a radio reset invalidates both before the next identification.
struct CardStorage {
    uint32_t window = 0xffffffffu;
    uint32_t cores[13]{};
};
static_assert(sizeof(CardStorage) == 56 && alignof(CardStorage) == 4);
static_assert(offsetof(CardStorage, window) == 0 && offsetof(CardStorage, cores) == 4);

class Backplane {
public:
    explicit Backplane(sdio::Bcm2712Host &host) noexcept : host_(host) {}
    bool identify(bool keep_alp) noexcept;
    bool upload(const MmioRegion &firmware, const FirmwareDescriptor &descriptor,
                uint8_t (&mac)[6], uint32_t &base) noexcept;
    bool read32(uint32_t address, uint32_t &value) noexcept;
    bool write32(uint32_t address, uint32_t value) noexcept;
    bool fifo(sdio::Direction direction, uint8_t *data, uint32_t size) noexcept;
    void renew_deadline() noexcept { host_.begin_firmware_probe(); }

private:
    sdio::Bcm2712Host &host_;
    CardStorage card_{};
};

class ControlLink;
bool start_radio(Backplane &bus, const MmioRegion &firmware, const FirmwareDescriptor &descriptor,
                 ControlLink &link, uint8_t (&mac)[6]) noexcept;
bool run_firmware_probe(sdio::Bcm2712Host &host, Backplane &bus, const MmioRegion &firmware,
                        const FirmwareDescriptor &descriptor, bool scan, bool irq) noexcept;

} // namespace pectin::wifi
