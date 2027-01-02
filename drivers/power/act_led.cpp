#include "act_led.hpp"
#include "aon_gpio.hpp"
#include "boot_device.hpp"
#include "../../crates/driver-power/native/led_policy.hpp"

namespace pectin::led {
namespace {

MmioRegion bank;
bool follows_sd;

Program program;

void write(uint32_t mask, uint32_t bits) noexcept {
    aon_gpio::modify(bank, aon_gpio::kData, mask, bits);
}

void drive(bool lit) noexcept {
    write(program.mask, program.levels[lit]);
}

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
    pectin_led_blink(program, read_load, write, [](uint32_t ms) noexcept { kpi_IOSleep(ms); });
}

} // namespace

bool start() noexcept {
    const auto &c = bootdev::activity_led();
    if (!c.valid || !aon_gpio::init() || !bank.map(aon_gpio::kPhys, 0x40)) return false;
    program = pectin_led_start(c, bank.rd32(aon_gpio::kIoDir),
                               []() noexcept { return bank.rd32(aon_gpio::kData); }, write);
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

void sd_request(bool active) noexcept {
    if (__atomic_load_n(&follows_sd, __ATOMIC_ACQUIRE)) drive(active);
}

} // namespace pectin::led
