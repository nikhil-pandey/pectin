#pragma once

#include "backplane.hpp"
#include "vma2_kpi.hpp"

namespace pectin::sdio {

enum class Direction : uint8_t { Read, Write };
enum class AddressMode : uint8_t { Fixed, Increment };
enum class TransferMode : uint8_t { Bytes, Blocks };

// Opaque Host<Kernel> in crates/driver-wifi/src/sdio_ffi.rs. Zeroed storage
// admits cleanup even if the station fails before controller initialization.
struct alignas(8) HostStorage {
    uint8_t bytes[176]{};
};
static_assert(sizeof(HostStorage) == 176 && alignof(HostStorage) == 8);

extern "C" {
bool pectin_wifi_host_restart(HostStorage *) noexcept;
bool pectin_wifi_host_read(HostStorage *, unsigned, uint32_t, uint8_t *) noexcept;
bool pectin_wifi_host_write(HostStorage *, unsigned, uint32_t, uint8_t) noexcept;
bool pectin_wifi_host_transfer(HostStorage *, bool, unsigned, uint32_t, bool, bool,
                               unsigned, uint8_t *, size_t) noexcept;
bool pectin_wifi_host_cores(HostStorage *, uint32_t *, uint32_t, wifi::WlanCores *) noexcept;
bool pectin_wifi_host_enable(HostStorage *, unsigned) noexcept;
uint16_t pectin_wifi_host_device(const HostStorage *) noexcept;
bool pectin_wifi_dat1_asserted(const IoMapping *) noexcept;
void pectin_wifi_dat1_enabled(const IoMapping *, bool) noexcept;
}

class Bcm2712Host {
public:
    Bcm2712Host() = default;
    Bcm2712Host(const Bcm2712Host &) = delete;
    Bcm2712Host &operator=(const Bcm2712Host &) = delete;
    ~Bcm2712Host();

    bool initialize(bool is_d0) noexcept;
    void begin_firmware_probe() noexcept;
    // DAT1 must be paused while the card loses power and its firmware.
    bool restart() noexcept { return pectin_wifi_host_restart(&state_); }

    bool read(unsigned function, uint32_t address, uint8_t &value) noexcept {
        return pectin_wifi_host_read(&state_, function, address, &value);
    }
    bool write(unsigned function, uint32_t address, uint8_t value) noexcept {
        return pectin_wifi_host_write(&state_, function, address, value);
    }
    bool transfer(Direction direction, unsigned function, uint32_t address,
                  AddressMode address_mode, TransferMode transfer_mode,
                  unsigned block_size, uint8_t *data, size_t size) noexcept {
        return pectin_wifi_host_transfer(&state_, direction == Direction::Write, function, address,
                                         address_mode == AddressMode::Increment,
                                         transfer_mode == TransferMode::Blocks, block_size, data, size);
    }
    bool read_cores(uint32_t &window, uint32_t erom, wifi::WlanCores &out) noexcept {
        return pectin_wifi_host_cores(&state_, &window, erom, &out);
    }
    bool enable_function(unsigned function) noexcept { return pectin_wifi_host_enable(&state_, function); }
    uint16_t wlan_device_id() const noexcept { return pectin_wifi_host_device(&state_); }

    // The interrupt filter can mask DAT1 during a command. It shares only
    // the immutable register map with the station worker.
    void enable_dat1(bool enabled) noexcept { pectin_wifi_dat1_enabled(&controller_, enabled); }
    bool dat1_asserted() const noexcept { return pectin_wifi_dat1_asserted(&controller_); }

private:
    HostStorage state_{};
    IoMapping controller_{};
};

}  // namespace pectin::sdio
