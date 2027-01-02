#include "cyw43455_firmware.hpp"
#include "cyw43455_link.hpp"

namespace pectin::wifi {

extern "C" {
bool pectin_wifi_identify(sdio::HostStorage *, CardStorage *, bool) noexcept;
bool pectin_wifi_start_firmware(sdio::HostStorage *, CardStorage *, const IoMapping *,
                                const FirmwareDescriptor *, uint8_t *, uint32_t *) noexcept;
bool pectin_wifi_backplane_read(sdio::HostStorage *, CardStorage *, uint32_t, uint32_t *) noexcept;
bool pectin_wifi_backplane_write(sdio::HostStorage *, CardStorage *, uint32_t, uint32_t) noexcept;
bool pectin_wifi_fifo(sdio::HostStorage *, CardStorage *, bool, uint8_t *, uint32_t) noexcept;
}

bool Backplane::identify(bool keep_alp) noexcept {
    return pectin_wifi_identify(&host_.state_, &card_, keep_alp);
}

bool Backplane::upload(const MmioRegion &firmware, const FirmwareDescriptor &descriptor,
                       uint8_t (&mac)[6], uint32_t &base) noexcept {
    return pectin_wifi_start_firmware(&host_.state_, &card_, &firmware.mapping(), &descriptor, mac, &base);
}

bool Backplane::read32(uint32_t address, uint32_t &value) noexcept {
    return pectin_wifi_backplane_read(&host_.state_, &card_, address, &value);
}

bool Backplane::write32(uint32_t address, uint32_t value) noexcept {
    return pectin_wifi_backplane_write(&host_.state_, &card_, address, value);
}

bool Backplane::fifo(sdio::Direction direction, uint8_t *data, uint32_t size) noexcept {
    return pectin_wifi_fifo(&host_.state_, &card_, direction == sdio::Direction::Write, data, size);
}

namespace {
[[gnu::noinline, clang::minsize]] bool same_bytes(const uint8_t *left, const uint8_t *right, uint32_t size) noexcept {
    for (uint32_t i = 0; i < size; ++i) if (left[i] != right[i]) return false;
    return true;
}

[[gnu::cold, clang::minsize]] bool load_clm(ControlLink &link, const MmioRegion &firmware, const FirmwareDescriptor &descriptor) noexcept {
    constexpr uint32_t header_bytes = 12, chunk = 400;
    uint8_t buffer[header_bytes + chunk];
    for (uint32_t position = 0; position < descriptor.clm_bytes; position += chunk) {
        const uint32_t remaining = descriptor.clm_bytes - position;
        const uint32_t size = remaining < chunk ? remaining : chunk;
        store_le16(buffer, 0x1000u | (position == 0 ? 2u : 0u) | (size == remaining ? 4u : 0u));
        store_le16(buffer + 2, 2); // CLM download type.
        store_le32(buffer + 4, size);
        store_le32(buffer + 8, 0); // Handler v1 does not require a CRC field.
        pectin_radio_copy_bytes(&firmware.mapping(), descriptor.binary_bytes + descriptor.nvram_bytes + position,
                                buffer + header_bytes, size);
        if (!link.iovar(kSetIovar, "clmload", buffer, size + header_bytes)) {
            uint8_t status[4]{};
            if (link.iovar(kGetIovar, "clmload_status", status, sizeof(status)))
                klog("[pectin:wifi] CLM firmware status=%u\n", load_le32(status));
            return false;
        }
    }
    klog("[pectin:wifi] CLM accepted (bytes=%u)\n", descriptor.clm_bytes);
    return true;
}

[[gnu::cold, clang::minsize]] bool check_version(ControlLink &link, const uint8_t (&mac)[6]) noexcept {
    uint8_t version[128];
    version[sizeof(version) - 1] = 0;
    uint8_t address[6]{};
    if (!link.iovar(kGetIovar, "ver", version, sizeof(version) - 1u, true) ||
        !link.iovar(kGetIovar, "cur_etheraddr", address, sizeof(address))) return false;
    constexpr char expected[] = "7.45.265";
    bool matched = false;
    for (unsigned i = 0; i < sizeof(version) && version[i]; ++i) {
        if (version[i] < ' ' || version[i] > '~') {
            version[i] = 0;
            break;
        }
        if (i + sizeof(expected) <= sizeof(version) &&
            same_bytes(version + i, reinterpret_cast<const uint8_t *>(expected), sizeof(expected) - 1u)) matched = true;
    }
    klog("[pectin:wifi] BCDC ver: %s\n", reinterpret_cast<const char *>(version));
    if (!matched || !same_bytes(address, mac, sizeof(address))) {
        klog("[pectin:wifi] firmware version or board MAC mismatch\n");
        return false;
    }
    klog("[pectin:wifi] BCDC cur_etheraddr matches firmware FDT\n");
    return true;
}
} // namespace

[[gnu::cold, clang::minsize]] bool start_radio(Backplane &bus, const MmioRegion &firmware,
                 const FirmwareDescriptor &descriptor, ControlLink &control, uint8_t (&mac)[6]) noexcept {
    uint32_t sdio = 0;
    if (!bus.upload(firmware, descriptor, mac, sdio)) return false;
    if (!control.ready(sdio)) {
        klog("[pectin:wifi] SDPCM firmware-ready handshake failed\n");
        return false;
    }
    return check_version(control, mac) && load_clm(control, firmware, descriptor);
}

[[gnu::cold, clang::minsize]] bool run_firmware_probe(sdio::Bcm2712Host &host, Backplane &bus,
                         const MmioRegion &firmware,
                         const FirmwareDescriptor &descriptor, bool scan, bool irq) noexcept {
    uint8_t mac[6]{};
    ControlLink control(bus);
    if (!start_radio(bus, firmware, descriptor, control, mac)) return false;
    if (!scan) return true;
    host.begin_firmware_probe(); // Give the optional radio-off-at-exit test its own deadline.
    sdio::Dat1Interrupt dat1(host);
    if (irq && !dat1.start()) {
        klog("[pectin:wifi] SDIO2 DAT1 setup failed\n");
        return false;
    }
    if (control.passive_scan(irq ? &dat1 : nullptr)) return true;
    klog("[pectin:wifi] passive scan probe failed\n");
    return false;
}

} // namespace pectin::wifi
