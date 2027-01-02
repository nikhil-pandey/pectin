#include "../translation/kept_sites.h"
#include "addon_slot.h"
#include "aes_accel.hpp"
#include "../../crates/kernel-keystore/native/identity.hpp"
#include "boot_device.hpp"
#include "cam_rp1_csi.hpp"
#include "display_bcm2712.hpp"
#include "eth_rp1_macb.hpp"
#include "header.hpp"
#include "rp1.hpp"
#include "hdmi_audio_bcm2712.hpp"
#include "v3d_service.hpp"
#include "nvme_bcm2712.hpp"
#include "nvstore_ean.hpp"
#include "../../crates/driver-power/native/button_policy.hpp"
#include "../../crates/driver-power/native/led_policy.hpp"
#include "aon_gpio.hpp"
#include "sdhci_bcm2712.hpp"
#include "smc_pi5.hpp"
#include "sysinfo_pi5.hpp"
#include "v3d71_hw.hpp"
#include "vc_mailbox.hpp"
#include "vma2_kpi.hpp"
#include "wifi_cyw43455.hpp"
#include "../../crates/kernel-runtime/native/startup_policy.hpp"

// Volatile: an installer fills the slot in the finished image.
extern "C" const volatile addon_slot pectin_addon_slot;

// The first word of the driver's data, where the EL1 shim looks for it.
extern "C" uint64_t *volatile pectin_kept_sites;

namespace pectin {
extern "C" void pectin_rp1_initialize(const uint32_t (*slots)[6]) noexcept;
extern "C" bool pectin_rtc_register(const mbox::property::Channel *, const uint32_t *charge,
                                    const uint32_t (*slots)[9]) noexcept;
extern "C" bool pectin_nvram_register(uint32_t count, uint32_t d0, uint32_t d1, uint32_t meta,
                                      uint32_t sync, uint32_t read, uint32_t write) noexcept;
extern "C" bool pectin_bluetooth_register(const mbox::property::Channel *, uint32_t (*revision)() noexcept,
                                           bool (*ethernet)(uint8_t *) noexcept, const uint32_t (*slots)[16]) noexcept;
extern "C" bool pectin_fan_init(const fan::Config *, const mbox::property::Channel *, const IoMapping *,
                                uint64_t rp1_base) noexcept;
namespace {

int addon_view(addon_scanout *out) { return display::addon_view(*out); }

int32_t addon_target(uintptr_t owner, addon_scanout *out) {
    return pectin_startup_scanout_target(display::addon_target(owner, *out), kIOReturnSuccess,
                                         kIOReturnNotReady, kIOReturnBusy, kIOReturnError);
}

int addon_flip(uintptr_t owner, uint32_t index) {
    return owner && pectin_startup_scanout_flip(display::scanout_flip(owner, index, nullptr));
}

const addon_host kAddonHost = {
    .bytes = sizeof(addon_host),
    .reserved = 0,
    .name = "pectin",
    .kext_lock = reinterpret_cast<void *const *>(&kpi_OSKext_sKextLock),
    .scanout_view = addon_view,
    .scanout_target = addon_target,
    .scanout_flip = addon_flip,
    .scanout_release = display::scanout_release,
    .monitor = display::addon_monitor,
};

void start_addon() {
    const uint32_t entry = pectin_addon_slot.entry;
    if (entry) reinterpret_cast<addon_entry_t>(reinterpret_cast<uintptr_t>(&pectin_addon_slot) + entry)(&kAddonHost);
}

void start_flag_sites() {
    static_assert(KEPT_SITES == 16384u, "FlagM table size in kept_sites.rs and fast_path.S");
    auto *sites = static_cast<uint64_t *>(kpi_IOMallocData(KEPT_SITES * sizeof(uint64_t)));
    if (!sites) return;
    for (unsigned i = 0; i < KEPT_SITES; ++i) const_cast<volatile uint64_t *>(sites)[i] = 0;
    __atomic_store_n(&pectin_kept_sites, sites, __ATOMIC_RELEASE);
}

// The drivers lie in Apple's acfs kext (interfaces/host_kext.py). XNU charges memory to the loaded kext that
// contains the caller.
void load_host_kext() {
    if (const int error = kpi_OSKextLoadKextWithIdentifier("com.apple.filesystems.acfs"))
        klog("[pectin:platform] host kext did not load: %#x\n", error);
}

// Matching can block before the rest of the board is ready. Get en0 into
// TimeSync's discovery window and satisfy the AES service wait first.
void unblock_matching() {
    bootdev::init(); // Firmware supplies the MAC on older Pi 5 and CM5 boards.
    header::prepare();
    static_assert(kHostPageSize == 16384);
    static_assert(kpi::kSlotMetaClassAlloc == 21 && kpi::kVtableSlotsOSMetaClass == 30);
    static constexpr uint32_t pci[] = {
        kpi::kVtableSlotsIOService, kpi::kSlotDtorD1, kpi::kSlotDtorD0, kpi::kSlotGetMetaClass,
        kpi::kSlotMatchPropertyTableScore, kpi::kSlotMatchPropertyTable,
    };
    static_assert([] {
        for (unsigned i = 1; i < 6; ++i) if (pci[i] >= pci[0]) return false;
        return true;
    }());
    pectin_rp1_initialize(&pci);
    eth::prepare_boot_mac();
    if (!eth::register_timesync_stub())
        klog("[pectin:platform] en0 unavailable for early clock discovery\n");
    keystore::init();
    aes::register_service();
    start_flag_sites();
}

void discover_board() {
    klog("[pectin:platform] initializing board and storage\n");
    mbox::init();
    sysinfo::publish();
    nvstore::init();
    // Before the SD driver, which shares the LED's GPIO bank.
    const auto &act = bootdev::activity_led();
    const auto started = led::pectin_led_start(act, &led::hardware, aon_gpio::kPhys, kHostPageSize - 1);
    if (started == led::Startup::input)
        klog("[pectin:led] ACT pin %u is not an output, leaving it alone\n", act.pin);
    if (started == led::Startup::unsupported)
        klog("[pectin:led] ACT trigger not supported, keeping its default state\n");
    if (started == led::Startup::failed || started == led::Startup::input)
        klog("[pectin:led] ACT LED left as the firmware set it\n");
    constexpr uint32_t rtc_slots[] = {
        kpi::kVtableSlotsIORTC, kpi::kSlotDtorD0, kpi::kSlotDtorD1, kpi::kSlotGetMetaClass,
        kpi::kSlotRtcGetGMTTimeOfDay, kpi::kSlotRtcSetGMTTimeOfDay,
        kpi::kSlotRtcGetUTCTimeOfDay, kpi::kSlotRtcSetUTCTimeOfDay, kpi::kSlotRtcSetAlarmEnable,
    };
    static_assert([](const auto &slots) {
        for (unsigned i = 1; i < 9; ++i) if (slots[i] >= slots[0]) return false;
        return true;
    }(rtc_slots));
    uint32_t charge = 0;
    const auto *channel = mbox::is_ready() ? mbox::board_channel() : nullptr;
    pectin_rtc_register(channel, channel && bootdev::rtc_charge_microvolts(charge) ? &charge : nullptr,
                        &rtc_slots);
    static_assert(kpi::kSlotMetaClassAlloc == 21 && kpi::kVtableSlotsOSMetaClass == 30);
    static_assert(kpi::kSlotDtorD0 < kpi::kVtableSlotsIONVRAMController &&
                  kpi::kSlotDtorD1 < kpi::kVtableSlotsIONVRAMController &&
                  kpi::kSlotGetMetaClass < kpi::kVtableSlotsIONVRAMController &&
                  kpi::kSlotNvramSync < kpi::kVtableSlotsIONVRAMController &&
                  kpi::kSlotNvramRead < kpi::kVtableSlotsIONVRAMController &&
                  kpi::kSlotNvramWrite < kpi::kVtableSlotsIONVRAMController);
    pectin_nvram_register(kpi::kVtableSlotsIONVRAMController, kpi::kSlotDtorD0, kpi::kSlotDtorD1,
                          kpi::kSlotGetMetaClass, kpi::kSlotNvramSync, kpi::kSlotNvramRead, kpi::kSlotNvramWrite);
    sdhci::register_service();
    nvme::register_nvme();
    start_addon();
}

void connect_peripherals() {
    klog("[pectin:platform] attaching display and peripherals\n");
    if (v3d::init()) v3d_svc::register_service();
    display::register_display();
    header::start();
    eth::register_ethernet();
    pectin_fan_init(&bootdev::cooling(), mbox::board_channel(), mbox::avs_mapping(), rp1::base());
    // Complete the WLAN probe before Bluetooth takes over the shared GPIO words.
    wifi::probe();
    pectin_runtime_enable_bluetooth();
    static constexpr uint32_t serial[16] = {
        kpi::kVtableSlotsIORS232SerialStreamSync, kpi::kSlotGetMetaClass, kpi::kSlotFree, kpi::kSlotSerAttach,
        kpi::kSlotSerAcquirePort, kpi::kSlotSerReleasePort, kpi::kSlotSerSetState, kpi::kSlotSerGetState,
        kpi::kSlotSerWatchState, kpi::kSlotSerNextEvent, kpi::kSlotSerExecuteEvent, kpi::kSlotSerRequestEvent,
        kpi::kSlotSerEnqueueEvent, kpi::kSlotSerDequeueEvent, kpi::kSlotSerEnqueueData, kpi::kSlotSerDequeueData,
    };
    static_assert([] {
        for (unsigned i = 1; i < 16; ++i) {
            if (serial[i] >= serial[0]) return false;
        }
        return true;
    }());
    pectin_bluetooth_register(mbox::board_channel(), mbox::cached_board_revision, eth::get_mac_address, &serial);
}

// The serial BSD startup path can retry root selection. Consume the one
// discovery opportunity before calling out, including on a non-board boot.
bool begin_discovery() {
    static bool pending = true;
    if (!pectin_startup_take_discovery(&pending)) return false;
    int enabled = 0;
    const bool present = kpi_PE_parse_boot_argn("pectin_pi5", &enabled, sizeof enabled);
    return pectin_startup_board_enabled(present, enabled);
}

// A lookup can supply a disk name even when it fails. Check the store on
// every named result, but only advertise a UUID for a selected root.
void report_media(const char *name, bool publish_uuid) {
    const auto id = bootdev::root_resolved(name);
    nvstore::verify_root(id, name);
    if (publish_uuid) bootdev::publish_boot_uuid(id);
}

void finish_search(bool start_services) {
    if (start_services) {
        pwrbtn::start();
        smc::start();
    }

    // Release deferred SD devices once startup disk numbering is settled.
    sdhci::root_device_resolved();
    if (!start_services) return;

    hdmi_audio::register_device();
    cam::init();
}

} // namespace

extern "C" int pectin_find_bsd_root(char *name, unsigned capacity,
                                             uint32_t *device, uint32_t *flags) {
    if (begin_discovery()) {
        load_host_kext();
        unblock_matching();
        discover_board();
        connect_peripherals();
    }
    const int status = kpi_IOFindBSDRoot(name, capacity, device, flags);
    const auto actions = pectin_startup_root_actions(name != nullptr, capacity, status);
    if (actions.report_media) report_media(name, actions.publish_uuid);
    finish_search(actions.start_services);
    return status;
}
} // namespace pectin
