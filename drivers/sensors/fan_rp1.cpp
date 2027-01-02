#include "../../crates/driver-sensors/native/fan_policy.hpp"
#include "boot_device.hpp"
#include "platform.hpp"
#include "rp1.hpp"
#include "v3d_service.hpp"
#include "vc_mailbox.hpp"
#include "vma2_kpi.hpp"

namespace pectin::fan {

namespace {

struct FanState {
    MmioRegion regions[5]; // Ordered by fan/rp1.rs Bank.
    Controller control;
    PollState polling;
    Program program;
    IOLock *lock;
};

FanState g_fan{};

constexpr Registers registers{
    [](uint32_t bank, const IoPages *pages, uint32_t bytes) noexcept {
        return g_fan.regions[bank].map_pages(*pages, bytes);
    },
    [](uint32_t bank, uint32_t offset) noexcept { return g_fan.regions[bank].rd32(offset); },
    [](uint32_t bank, uint32_t offset, uint32_t value) noexcept { g_fan.regions[bank].wr32(offset, value); },
    udelay,
};

Board open_fan(const char *route, bool valid) noexcept {
    if (auto *pe = kpi_IOService_getPlatform()) {
        kpi_IORegistryEntry_setPropStr(pe, "Pi5FanRoute", route);
        kpi_IORegistryEntry_setPropBool(pe, "Pi5FanCurveValid", valid);
    }
    g_fan.lock = kpi_IOLockAlloc();
    return {rp1::base(), kHostPageSize - 1, g_fan.lock != nullptr};
}

void publish(const Controller &c) noexcept {
    auto *pe = kpi_IOService_getPlatform();
    if (!pe) return;
    pectin_fan_publish(&c, pe, kpi_IORegistryEntry_setPropBool, kpi_IORegistryEntry_setPropStr,
                       kpi_IORegistryEntry_setPropU64);
}

bool poll(bool initial = false) noexcept {
    bool stats;
    const auto &cfg = bootdev::cooling();
    uint32_t temp = 0;
    const bool temp_ok = mbox::get_temperature(&temp);
    Controller copy;
    {
        platform::ScopedIoLock guard(g_fan.lock);
        auto &c = g_fan.control;
        stats = pectin_fan_poll(&g_fan.polling, &c, &cfg, &g_fan.program, &registers, temp, temp_ok, initial);
        copy = c;
    }
    publish(copy);
    return stats;
}

void fan_thread(void *) {
    for (;;) {
        kpi_IOSleep(g_fan.program.period_ms);
        if (poll()) v3d_svc::update_perf_stats();
    }
}

} // namespace

bool init() noexcept {
    const auto &cfg = bootdev::cooling();
    uint32_t mode = 3;
    kpi_PE_parse_boot_argn("pi5_fan", &mode, sizeof(mode));
    auto &c = g_fan.control;
    g_fan.program = pectin_fan_start(&c, &cfg, mode, open_fan, &registers);
    if (!g_fan.lock) return false;
    poll(true);
    // The worker can borrow the entire controller once it starts.
    const bool active = c.state.active;
    if (!kpi_IOCreateThread(fan_thread,nullptr)) {
        if (active) {
            pectin_fan_worker_failed(&c, &g_fan.program, &registers);
            publish(c);
        }
        return false;
    }
    return active;
}

void query_telemetry(Telemetry &out) noexcept {
    platform::ScopedIoLock guard(g_fan.lock);
    out = g_fan.control.state;
}

Result request(void *client, bool mode, uint32_t value) noexcept {
    platform::ScopedIoLock guard(g_fan.lock);
    if (!g_fan.program.pwm) return Result::Unavailable;
    return g_fan.control.request(client,mode,value,kpi_kauth_getuid() == 0);
}

void release(void *client) noexcept {
    // Without a lock PWM control never starts and no client can own it.
    if (!g_fan.lock) return;
    platform::ScopedIoLock guard(g_fan.lock);
    g_fan.control.release(client);
}

} // namespace pectin::fan
