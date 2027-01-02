#pragma once

#include "../../crates/kernel-iokit/native/dma.hpp"

namespace pectin::wifi { class ControlLink; }

namespace pectin::sdio {

// Opaque Host<Kernel> in crates/driver-wifi/src/sdio_ffi.rs. Zeroed storage
// admits cleanup even if the station fails before controller initialization.
struct alignas(8) HostStorage {
    uint8_t bytes[176]{};
};
static_assert(sizeof(HostStorage) == 176 && alignof(HostStorage) == 8);

extern "C" {
bool pectin_wifi_host_init(HostStorage *, IoMapping *, const platform::StorageOps *, bool) noexcept;
void pectin_wifi_host_release(HostStorage *) noexcept;
void pectin_wifi_host_probe(HostStorage *) noexcept;
bool pectin_wifi_host_restart(HostStorage *) noexcept;
}

class Bcm2712Host {
public:
    Bcm2712Host() = default;
    Bcm2712Host(const Bcm2712Host &) = delete;
    Bcm2712Host &operator=(const Bcm2712Host &) = delete;
    ~Bcm2712Host() { pectin_wifi_host_release(&state_); }

    bool initialize(bool is_d0) noexcept {
        return pectin_wifi_host_init(&state_, &controller_, &platform::kStorageOps, is_d0);
    }
    void begin_firmware_probe() noexcept { pectin_wifi_host_probe(&state_); }
    // DAT1 must be paused while the card loses power and its firmware.
    bool restart() noexcept { return pectin_wifi_host_restart(&state_); }

private:
    friend class Dat1Interrupt;
    friend class wifi::ControlLink;
    HostStorage state_{};
    IoMapping controller_{};
};

}  // namespace pectin::sdio
