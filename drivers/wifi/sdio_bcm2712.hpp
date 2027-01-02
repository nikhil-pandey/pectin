#pragma once

#include "vma2_kpi.hpp"

namespace pectin::wifi { class Backplane; class ControlLink; }

namespace pectin::sdio {

enum class Direction : uint8_t { Read, Write };
// Opaque Host<Kernel> in crates/driver-wifi/src/sdio_ffi.rs. Zeroed storage
// admits cleanup even if the station fails before controller initialization.
struct alignas(8) HostStorage {
    uint8_t bytes[176]{};
};
static_assert(sizeof(HostStorage) == 176 && alignof(HostStorage) == 8);

extern "C" {
bool pectin_wifi_host_restart(HostStorage *) noexcept;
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

private:
    friend class Dat1Interrupt;
    friend class wifi::Backplane;
    friend class wifi::ControlLink;
    HostStorage state_{};
    IoMapping controller_{};
};

}  // namespace pectin::sdio
