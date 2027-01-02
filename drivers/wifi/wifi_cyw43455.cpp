#include "wifi_cyw43455.hpp"
#include "platform.hpp"
#include "sdio_bcm2712_dat1.hpp"

#include "cyw43455_debug.hpp"
#include "cyw43455_link.hpp"
#include "vc_mailbox.hpp"
#if PECTIN_WIFI_NATIVE_RUNTIME
#include "wifi_native_registry.hpp"
#endif

namespace pectin::sdio {

extern "C" bool pectin_wifi_host_init(HostStorage *, IoMapping *, const platform::StorageOps *, bool) noexcept;
extern "C" void pectin_wifi_host_release(HostStorage *) noexcept;
extern "C" void pectin_wifi_host_probe(HostStorage *) noexcept;

bool Bcm2712Host::initialize(bool is_d0) noexcept {
    return pectin_wifi_host_init(&state_, &controller_, &platform::kStorageOps, is_d0);
}

Bcm2712Host::~Bcm2712Host() {
    pectin_wifi_host_release(&state_);
}

void Bcm2712Host::begin_firmware_probe() noexcept {
    pectin_wifi_host_probe(&state_);
}

bool Dat1Interrupt::start() noexcept {
    return pectin_wifi_dat1_start(&filter_, &registration_, &host_.state_, &host_.controller_);
}

Dat1Interrupt::~Dat1Interrupt() {
    pectin_wifi_dat1_release(&filter_, &registration_, &host_.state_);
}

bool Dat1Interrupt::rearm_after_drain() noexcept {
    return pectin_wifi_dat1_rearm(&filter_, &registration_, &host_.state_, false);
}

bool Dat1Interrupt::wait(uint64_t deadline_abs) noexcept {
    return pectin_wifi_dat1_wait(&filter_, deadline_abs);
}

} // namespace pectin::sdio

namespace pectin::wifi {
void probe() noexcept {
    int enabled = 1;
    (void)kpi_PE_parse_boot_argn("pi5_wifi", &enabled, sizeof(enabled));
    if (enabled == 0) return;
    mbox::Telemetry board{};
    mbox::query_telemetry(board);
    const bool new_style = (board.board_rev & (1u << 23)) != 0u;
    const uint32_t proc = (board.board_rev >> 12) & 0xfu;
    const uint32_t model = (board.board_rev >> 4) & 0xffu;
    if (!new_style || proc != 4u || (model != 0x17u && model != 0x18u && model != 0x19u && model != 0x1au)) {
        klog("[pectin:wifi] unsupported board revision %08x\n", board.board_rev);
        return;
    }
    MmioRegion firmware;
    FirmwareDescriptor descriptor{};
    if (!pectin_wifi_map_firmware(&firmware.mapping(), &descriptor)) {
        klog("[pectin:wifi] firmware handoff missing or invalid; SDIO probe skipped\n");
        return;
    }

    int firmware_enabled = 1;
    (void)kpi_PE_parse_boot_argn("pi5_wifi_fw", &firmware_enabled, sizeof(firmware_enabled));
    const bool run_firmware = firmware_enabled != 0;
    const bool is_d0 = platform::pectin_board_is_d0(board.board_rev);
    int debug = 0;
    kpi_PE_parse_boot_argn("pi5_wifi_debug", &debug, sizeof(debug));
#if PECTIN_WIFI_NATIVE_RUNTIME
    int native_enabled = 1;
    (void)kpi_PE_parse_boot_argn("pi5_wifi_native", &native_enabled, sizeof(native_enabled));
    if (native_enabled != 0) {
        if (debug == 1) {
            klog("[pectin:wifi] choose one radio owner: pi5_wifi_native or pi5_wifi_debug\n");
            return;
        }
        if (!run_firmware || !native::start_native_station(is_d0, firmware, descriptor))
            klog("[pectin:wifi] native station initialization failed before IOKit start\n");
        return;
    }
#endif
#if !PECTIN_WIFI_NATIVE_RUNTIME
    if (debug == 1) {
        if (!run_firmware || !start_debug_station(is_d0, firmware, descriptor))
            klog("[pectin:wifi] wifi-debug initialization failed; releasing WLAN pins\n");
        return;
    }
#endif
    sdio::Bcm2712Host host;
    bool success;
    {
        ControlLink control(host);
        if (!host.initialize(is_d0) || !pectin_wifi_identify(&control.transport, run_firmware)) {
            klog("[pectin:wifi] SDIO probe stopped; releasing WLAN pins\n");
            return;
        }
        if (!run_firmware) {
            klog("[pectin:wifi] CYW43455 transport identified; ending probe before firmware upload\n");
            return;
        }
        int scan = 0, irq = 0;
        kpi_PE_parse_boot_argn("pi5_wifi_scan", &scan, sizeof(scan));
        kpi_PE_parse_boot_argn("pi5_wifi_irq", &irq, sizeof(irq));
        host.begin_firmware_probe();
        success = pectin_wifi_probe_radio(control.worker(), &firmware.mapping(), &descriptor, scan == 1, irq == 1);
    }
    if (success) {
        klog("[pectin:wifi] firmware probe PASS; releasing WLAN pins\n");
    } else {
        klog("[pectin:wifi] firmware probe stopped; releasing WLAN pins\n");
    }
}

}  // namespace pectin::wifi
