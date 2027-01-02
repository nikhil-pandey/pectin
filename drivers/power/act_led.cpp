#include "act_led.hpp"
#include "aon_gpio.hpp"
#include "boot_device.hpp"
#include "../../crates/driver-power/native/led_policy.hpp"

namespace pectin::aon_gpio {
IOSimpleLock *shared_lock;
}

namespace pectin::led {
namespace {

MmioRegion bank;
constexpr auto gpio = aon_gpio::bank(bank);
bool follows_sd;
Program program;

Load read_load() noexcept {
    struct {
        uint32_t ldavg[3];
        long fscale;
    } load{};
    size_t size = sizeof load;
    const bool ok = !kpi_kernel_sysctlbyname("vm.loadavg", &load, &size, nullptr, 0) && size == sizeof load;
    return {load.ldavg[0], ok ? load.fscale : 0};
}

void blink(void *) noexcept {
    pectin_led_blink(program, &gpio, read_load, [](uint32_t ms) noexcept { kpi_IOSleep(ms); });
}

} // namespace

bool start() noexcept {
    const auto &c = bootdev::activity_led();
    if (!pectin_led_start(c, &gpio, kpi_IOSimpleLockAlloc, aon_gpio::kPhys, kHostPageSize - 1,
                          [](const IoPages *pages, size_t size) noexcept { return bank.map_pages(*pages, size); },
                          &program)) return false;
    switch (program.action) {
    case Action::input:
        klog("[pectin:led] ACT pin %u is not an output, leaving it alone\n", c.pin);
        return false;
    case Action::sd:
        // Publish the immutable GPIO levels before the SD request callback can use them.
        __atomic_store_n(&follows_sd, true, __ATOMIC_RELEASE);
        break;
    case Action::timer:
    case Action::heartbeat:
        return kpi_IOCreateThread(blink, nullptr) != nullptr;
    case Action::unsupported:
        klog("[pectin:led] ACT trigger not supported, keeping its default state\n");
        break;
    case Action::ready: break;
    }
    return true;
}

const aon_gpio::Bank *sd_activity(bool active, uint32_t *mask, uint32_t *bits) noexcept {
    if (!__atomic_load_n(&follows_sd, __ATOMIC_ACQUIRE)) return nullptr;
    *mask = program.mask;
    *bits = program.levels[active];
    return &gpio;
}

} // namespace pectin::led
